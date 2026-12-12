//! Entité GPUI autour du store du cœur : une boucle attend les événements du
//! navigateur ou la prochaine échéance (backoff, heartbeat, délais), les passe
//! au store, exécute ses opérations de socket et réémet ses événements.

use std::pin::pin;
use std::rc::Rc;
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc::{self, UnboundedReceiver};
use futures::future::{Either, select};
use gpui::{AsyncApp, Context, EventEmitter, Task, WeakEntity};
use zra_core::settings::Page;
use zra_core::store::{Store, StoreEvent};

use crate::web::{Input, SocketDriver, WebPlatform, install_wake_listeners, now_ms};

/// Sans échéance (aucun poste), la boucle se réveille quand même de temps en temps.
const IDLE_WAIT_MS: u64 = 60_000;

pub struct ZraStore {
    pub core: Store,
    driver: SocketDriver,
    _driver_loop: Task<()>,
}

impl EventEmitter<StoreEvent> for ZraStore {}

impl ZraStore {
    pub fn new(page: Page, cx: &mut Context<Self>) -> Self {
        let (sender, receiver) = mpsc::unbounded();
        install_wake_listeners(sender.clone());
        let driver_loop = cx.spawn(async move |this, cx| drive(this, receiver, cx).await);
        let mut this = Self {
            core: Store::new(Rc::new(WebPlatform), page),
            driver: SocketDriver::new(sender),
            _driver_loop: driver_loop,
        };
        this.core.init();
        this.flush(cx);
        this
    }

    fn input(&mut self, input: Input) {
        let core = &mut self.core;
        match input {
            Input::Open(machine, socket) => core.socket_open(&machine, socket),
            Input::Message(machine, socket, text) => core.socket_message(&machine, socket, &text),
            Input::Error(machine, socket) => core.socket_error(&machine, socket),
            Input::Closed(machine, socket) => core.socket_closed(&machine, socket),
            Input::Diagnosis(machine, diagnosis) => core.diagnosis(&machine, diagnosis),
            Input::Wake => core.refresh_all(),
        }
    }

    /// Exécute les opérations de socket et réémet les événements du store.
    fn flush(&mut self, cx: &mut Context<Self>) {
        for (machine, op) in self.core.ops.drain(..) {
            self.driver.run(machine, op);
        }
        let events = std::mem::take(&mut self.core.events);
        if events.is_empty() {
            return;
        }
        for event in events {
            log::debug!("[store] {event:?}");
            cx.emit(event);
        }
        cx.notify();
    }
}

/// S'arrête avec le store (entité relâchée ou canal fermé).
async fn drive(this: WeakEntity<ZraStore>, mut receiver: UnboundedReceiver<Input>, cx: &mut AsyncApp) {
    loop {
        let Ok(deadline) = this.update(cx, |store, _| store.core.next_deadline()) else { return };
        let wait = deadline.map_or(IDLE_WAIT_MS, |deadline| deadline.saturating_sub(now_ms()));
        let timer = cx.background_executor().timer(Duration::from_millis(wait));
        let input = match select(receiver.next(), pin!(timer)).await {
            Either::Left((Some(input), _)) => Some(input),
            Either::Left((None, _)) => return,
            Either::Right(_) => None,
        };
        let applied = this.update(cx, |store, cx| {
            match input {
                Some(input) => store.input(input),
                None => store.core.tick(),
            }
            store.flush(cx);
        });
        if applied.is_err() {
            return;
        }
    }
}
