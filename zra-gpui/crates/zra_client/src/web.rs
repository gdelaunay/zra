//! Plateforme navigateur : horloge, stockage, page, WebSocket, fetch.
//! Les événements des sockets et du navigateur remontent au store par un
//! canal ([`Input`]) ; le store y répond par des [`SocketOp`].

use std::collections::HashMap;

use futures::channel::mpsc::UnboundedSender;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{CloseEvent, Event, MessageEvent, RequestCache, RequestInit, Response, WebSocket};
use zra_core::Platform;
use zra_core::link::{Diagnosis, SocketId, SocketOp};
use zra_core::settings::Page;

/// Sonde des marqueurs `/zra-relay` et `/zra-daemon` au démarrage : vite tranchée.
const MARKER_TIMEOUT_MS: u32 = 3_000;
/// GET de diagnostic d'un poste injoignable.
const DIAGNOSIS_TIMEOUT_MS: u32 = 5_000;
/// Réseau revenu : on laisse à la pile réseau le temps de s'installer.
const ONLINE_SETTLE_MS: i32 = 1_000;

pub struct WebPlatform;

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

/// Événement du navigateur vers le store. Le canal ne se ferme qu'avec le
/// store, page en cours de fermeture : l'événement n'a alors plus de destinataire.
fn forward(sender: &UnboundedSender<Input>, input: Input) {
    sender.unbounded_send(input).ok();
}

pub fn now_ms() -> u64 {
    js_sys::Date::now() as u64
}

impl Platform for WebPlatform {
    fn now_ms(&self) -> u64 {
        now_ms()
    }

    fn now_iso(&self) -> String {
        js_sys::Date::new_0().to_iso_string().into()
    }

    fn random(&self) -> f64 {
        js_sys::Math::random()
    }

    fn storage_get(&self, key: &str) -> Option<String> {
        storage()?.get_item(key).ok()?
    }

    fn storage_set(&self, key: &str, value: &str) {
        let Some(storage) = storage() else {
            log::warn!("[web] localStorage indisponible : {key} reste en mémoire");
            return;
        };
        if let Err(error) = storage.set_item(key, value) {
            log::warn!("[web] {key} non enregistré, reste en mémoire ({error:?})");
        }
    }

    fn user_agent(&self) -> String {
        web_sys::window().and_then(|window| window.navigator().user_agent().ok()).unwrap_or_default()
    }
}

pub fn navigator_language() -> String {
    web_sys::window().and_then(|window| window.navigator().language()).unwrap_or_default()
}

/// GET sans cache, borné à `timeout_ms` ; `None` : injoignable.
async fn fetch(url: &str, timeout_ms: u32) -> Option<Response> {
    let init = RequestInit::new();
    init.set_cache(RequestCache::NoStore);
    init.set_signal(Some(&web_sys::AbortSignal::timeout_with_u32(timeout_ms)));
    let promise = web_sys::window()?.fetch_with_str_and_init(url, &init);
    JsFuture::from(promise).await.ok()?.dyn_into::<Response>().ok()
}

/// Marqueur `GET <origine><path>` : `{ <field>: true }`.
async fn marker(origin: &str, path: &str, field: &str) -> bool {
    let Some(response) = fetch(&format!("{origin}{path}"), MARKER_TIMEOUT_MS).await.filter(Response::ok) else { return false };
    let Ok(json) = response.json() else { return false };
    let Ok(value) = JsFuture::from(json).await else { return false };
    js_sys::Reflect::get(&value, &field.into()).ok().and_then(|marked| marked.as_bool()).unwrap_or(false)
}

/// La page servie, et qui la sert : relais (`/zra-relay`), sinon daemon (`/zra-daemon`).
pub async fn detect_page() -> Page {
    let Some(location) = web_sys::window().map(|window| window.location()) else { return Page::default() };
    let mut page = Page {
        protocol: location.protocol().unwrap_or_default(),
        hostname: location.hostname().unwrap_or_default(),
        port: location.port().unwrap_or_default(),
        origin: location.origin().unwrap_or_default(),
        relay: false,
        daemon_origin: false,
    };
    if page.protocol.starts_with("http") {
        page.relay = marker(&page.origin, "/zra-relay", "relay").await;
        if !page.relay {
            page.daemon_origin = marker(&page.origin, "/zra-daemon", "daemon").await;
        }
    }
    page
}

/// Ce qui remonte du navigateur vers le store ; le `String` est l'id du poste.
pub enum Input {
    Open(String, SocketId),
    Message(String, SocketId, String),
    Error(String, SocketId),
    Closed(String, SocketId),
    Diagnosis(String, Diagnosis),
    /// Premier plan, réseau revenu : reconnexion sans attendre le backoff.
    Wake,
}

struct Socket {
    web_socket: WebSocket,
    _on_open: Closure<dyn FnMut(Event)>,
    _on_message: Closure<dyn FnMut(MessageEvent)>,
    _on_error: Closure<dyn FnMut(Event)>,
    _on_close: Closure<dyn FnMut(CloseEvent)>,
}

impl Socket {
    /// Détache les handlers puis ferme : plus aucun événement ne remonte.
    fn abandon(self) {
        self.web_socket.set_onopen(None);
        self.web_socket.set_onmessage(None);
        self.web_socket.set_onerror(None);
        self.web_socket.set_onclose(None);
        if let Err(error) = self.web_socket.close() {
            log::debug!("[link] fermeture de la socket abandonnée ({error:?})");
        }
    }
}

pub struct SocketDriver {
    sender: UnboundedSender<Input>,
    sockets: HashMap<(String, SocketId), Socket>,
}

impl SocketDriver {
    pub fn new(sender: UnboundedSender<Input>) -> Self {
        Self { sender, sockets: HashMap::new() }
    }

    pub fn run(&mut self, machine: String, op: SocketOp) {
        match op {
            SocketOp::Open { socket, url } => self.open(machine, socket, &url),
            SocketOp::Send { socket, text } => {
                let sent = self
                    .sockets
                    .get(&(machine.clone(), socket))
                    .is_some_and(|current| current.web_socket.send_with_str(&text).is_ok());
                if !sent {
                    forward(&self.sender, Input::Closed(machine, socket));
                }
            }
            SocketOp::Close { socket } => {
                if let Some(abandoned) = self.sockets.remove(&(machine, socket)) {
                    abandoned.abandon();
                }
            }
            SocketOp::Diagnose { url } => {
                let sender = self.sender.clone();
                spawn_local(async move {
                    let result = match fetch(&url, DIAGNOSIS_TIMEOUT_MS).await {
                        Some(response) => Diagnosis::Http(response.status()),
                        None => Diagnosis::Unreachable,
                    };
                    forward(&sender, Input::Diagnosis(machine, result));
                });
            }
        }
    }

    fn open(&mut self, machine: String, socket: SocketId, url: &str) {
        let web_socket = match WebSocket::new(url) {
            Ok(web_socket) => web_socket,
            Err(error) => {
                log::warn!("[link] {machine} : WebSocket refusé ({error:?})");
                forward(&self.sender, Input::Closed(machine, socket));
                return;
            }
        };
        let notify = |make: fn(String, SocketId) -> Input| {
            let (sender, machine) = (self.sender.clone(), machine.clone());
            move || forward(&sender, make(machine.clone(), socket))
        };
        let on_open = Closure::<dyn FnMut(Event)>::new({
            let notify_open = notify(Input::Open);
            move |_| notify_open()
        });
        let on_error = Closure::<dyn FnMut(Event)>::new({
            let notify_error = notify(Input::Error);
            move |_| notify_error()
        });
        let on_close = Closure::<dyn FnMut(CloseEvent)>::new({
            let notify_closed = notify(Input::Closed);
            move |event: CloseEvent| {
                log::debug!("[link] socket fermée (code={} raison={})", event.code(), event.reason());
                notify_closed()
            }
        });
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new({
            let (sender, machine) = (self.sender.clone(), machine.clone());
            move |event: MessageEvent| {
                // Le protocole est en trames texte ; le reste est ignoré.
                if let Some(text) = event.data().as_string() {
                    forward(&sender, Input::Message(machine.clone(), socket, text));
                }
            }
        });
        web_socket.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        web_socket.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        web_socket.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        web_socket.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        let state = Socket { web_socket, _on_open: on_open, _on_message: on_message, _on_error: on_error, _on_close: on_close };
        self.sockets.insert((machine, socket), state);
    }
}

/// Retour au premier plan et réseau revenu → `Input::Wake`. Les handlers
/// vivent aussi longtemps que la page.
pub fn install_wake_listeners(sender: UnboundedSender<Input>) {
    let Some(window) = web_sys::window() else { return };
    if let Some(document) = window.document() {
        let sender = sender.clone();
        let on_visible = Closure::<dyn FnMut(Event)>::new(move |_| {
            let visible = web_sys::window()
                .and_then(|window| window.document())
                .is_some_and(|document| document.visibility_state() == web_sys::VisibilityState::Visible);
            if visible {
                forward(&sender, Input::Wake);
            }
        });
        if let Err(error) = document.add_event_listener_with_callback("visibilitychange", on_visible.as_ref().unchecked_ref()) {
            log::error!("[web] retour au premier plan non suivi ({error:?})");
        }
        on_visible.forget();
    }
    let on_online = Closure::<dyn FnMut(Event)>::new(move |_| {
        let sender = sender.clone();
        let wake = Closure::once_into_js(move || forward(&sender, Input::Wake));
        let Some(window) = web_sys::window() else { return };
        if let Err(error) = window.set_timeout_with_callback_and_timeout_and_arguments_0(wake.unchecked_ref(), ONLINE_SETTLE_MS) {
            log::warn!("[web] réveil après retour du réseau impossible ({error:?})");
        }
    });
    if let Err(error) = window.add_event_listener_with_callback("online", on_online.as_ref().unchecked_ref()) {
        log::error!("[web] retour du réseau non suivi ({error:?})");
    }
    on_online.forget();
}
