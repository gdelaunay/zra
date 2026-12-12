//! État du client : postes, threads, timelines (port de `store.js`).
//!
//! Le store ne connaît que le protocole ZRA. Il ne réinterprète jamais
//! `acp_event.update` : il le passe à la [`Timeline`]. Il dépose ce qui a
//! changé dans `events` (pour la vue) et les opérations de socket dans `ops`
//! (pour la plateforme) ; chaque point d'entrée public les met à jour.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::rc::Rc;

use serde_json::Value;

use crate::Platform;
use crate::link::{Diagnosis, Link, LinkEvent, SocketId, SocketOp, Status};
use crate::mentions::{mention_names, uri_name};
use crate::protocol::{
    AgentCommand, Choice, ClientMsg, ElicitationAction, ErrorMsg, FileEntry, KeepAwake, KeepAwakeMode, MachineInfo, QueuedMessage,
    ResolvedBy, SendMode, ServerMsg, SessionOption, ThreadLife, ThreadStateMsg, ThreadSummary, Turn, ZedProject, error_code, option_key,
};
use crate::settings::{Page, Settings, machine_url, origin_machine};
use crate::timeline::{Change, EntryId, EntryKind, EventMeta, Role, Timeline, block_text, blocks_text};
use crate::tr;

const DRAFTS_KEY: &str = "zra.drafts.v1";
/// Âge au-delà duquel la liste des fichiers (mentions @) est redemandée, comme le cache du daemon.
const FILES_TTL_MS: u64 = 30_000;
/// Le daemon abandonne une création à 30 s ; au-delà, la réponse s'est perdue.
const CREATION_TIMEOUT_MS: u64 = 45_000;
/// Poste implicite, déduit de la page.
pub const ORIGIN_MACHINE_ID: &str = "origin";

/// Un thread d'un poste.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ThreadKey {
    pub machine_id: String,
    pub thread_id: String,
}

impl ThreadKey {
    pub fn new(machine_id: &str, thread_id: &str) -> Self {
        Self { machine_id: machine_id.into(), thread_id: thread_id.into() }
    }
}

/// `<poste>/<thread>` : la clé des brouillons stockés, la même que dans la PWA.
impl fmt::Display for ThreadKey {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{}/{}", self.machine_id, self.thread_id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MachineConfig {
    pub id: String,
    pub target: String,
    pub url: String,
    pub label: Option<String>,
    /// Déduit de la page (« Ce poste ») : son nom vient du daemon.
    pub implicit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineStatus {
    Idle,
    Connecting,
    Online,
    Offline,
    /// Appairage requis.
    Locked,
}

pub struct Machine {
    pub id: String,
    pub target: String,
    pub url: String,
    pub label: Option<String>,
    pub implicit: bool,
    pub status: MachineStatus,
    pub info: Option<MachineInfo>,
    /// Threads montrés (voir [`ThreadSummary::listed`]).
    pub threads: Vec<ThreadSummary>,
    /// Projets du sidebar de Zed, dans son ordre ; `None` : le poste ne le dit pas.
    pub projects: Option<Vec<ZedProject>>,
    /// `None` : pas encore reçu, ou poste ancien.
    pub keep_awake: Option<KeepAwake>,
    pub error: Option<String>,
    pub link: Link,
}

/// Refus de l'agent : callout au-dessus du composer.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentError {
    pub message: String,
    pub code: Option<Value>,
    pub data: Option<Value>,
    pub prompt: Option<Value>,
    pub at: u64,
}

#[derive(Clone, Debug)]
struct Buffered {
    update: Value,
    at: Option<String>,
    seq: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct ThreadState {
    pub summary: Option<ThreadSummary>,
    pub life: ThreadLife,
    pub turn: Turn,
    /// Départ du tour en cours (ms epoch), `None` hors tour.
    pub turn_since: Option<u64>,
    pub queue: Vec<QueuedMessage>,
    pub modes: Vec<Choice>,
    pub models: Vec<Choice>,
    /// Sélecteurs de l'agent hors mode et modèle (effort, mode rapide…).
    pub options: Vec<SessionOption>,
    pub commands: Vec<AgentCommand>,
    pub current_mode_id: Option<String>,
    pub current_model_id: Option<String>,
    pub subscribed: bool,
    pub history_pending: bool,
    pub history_complete: bool,
    pub history_error: Option<String>,
    pub history_error_code: Option<String>,
    pub agent_error: Option<AgentError>,
    /// `seq` jusqu'auquel la timeline est à jour (`subscribe.since`).
    pub seq: Option<u64>,
    /// Fin de tour jamais vue : pastille dans la liste.
    pub unseen: bool,
    buffer: Vec<Buffered>,
    /// Échos locaux encore à remplacer par le message réel.
    local_echoes: Vec<EntryId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Creation {
    pub agent_id: String,
    pub folder_paths: Option<Vec<String>>,
    pub project_name: Option<String>,
    pub error: Option<String>,
    deadline: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FilesList {
    at: u64,
    pub entries: Vec<FileEntry>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TimelineUpdate {
    /// Timeline reconstruite (historique) : tout repeindre.
    Reset,
    Changes(Vec<Change>),
    Removed(Vec<EntryId>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoreError {
    pub machine_id: String,
    pub machine_label: Option<String>,
    pub code: String,
    pub message: String,
    pub thread_id: Option<String>,
    /// Déjà montré ailleurs (callout de l'écran de création) : pas de toast.
    pub handled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StoreEvent {
    Machines,
    Threads,
    Paired { machine_id: String },
    State(ThreadKey),
    Timeline { key: ThreadKey, update: TimelineUpdate },
    Files(ThreadKey),
    Draft(ThreadKey),
    ThreadCreated { key: ThreadKey, agent_id: Option<String>, pending: bool },
    ProjectCreated { machine_id: String, folder_paths: Vec<String> },
    Creating { machine_id: String },
    Error(StoreError),
    /// Fin de tour (le « tu-dum » de Zed).
    TurnEnded(ThreadKey),
}

pub struct Store {
    platform: Rc<dyn Platform>,
    pub page: Page,
    pub settings: Settings,
    pub machines: Vec<Machine>,
    pub threads: HashMap<ThreadKey, ThreadState>,
    pub timelines: HashMap<ThreadKey, Timeline>,
    pub creations: HashMap<String, Creation>,
    files: HashMap<ThreadKey, FilesList>,
    files_pending: HashSet<ThreadKey>,
    drafts: BTreeMap<String, String>,
    pub events: Vec<StoreEvent>,
    pub ops: Vec<(String, SocketOp)>,
}

impl Store {
    pub fn new(platform: Rc<dyn Platform>, page: Page) -> Self {
        let settings = Settings::load(platform.as_ref());
        let drafts = platform
            .storage_get(DRAFTS_KEY)
            .and_then(|stored| {
                serde_json::from_str(&stored)
                    .inspect_err(|error| log::warn!("[store] brouillons illisibles, ignorés ({error})"))
                    .ok()
            })
            .unwrap_or_default();
        Self {
            platform,
            page,
            settings,
            machines: Vec::new(),
            threads: HashMap::new(),
            timelines: HashMap::new(),
            creations: HashMap::new(),
            files: HashMap::new(),
            files_pending: HashSet::new(),
            drafts,
            events: Vec::new(),
            ops: Vec::new(),
        }
    }

    fn now(&self) -> u64 {
        self.platform.now_ms()
    }

    /// Postes de départ : l'implicite (déduit de la page), puis les enregistrés.
    pub fn init(&mut self) {
        let mut configs = Vec::new();
        if let Some(implicit) = origin_machine(&self.page) {
            configs.push(MachineConfig {
                id: ORIGIN_MACHINE_ID.into(),
                target: implicit.url.clone(),
                url: implicit.url,
                label: Some(implicit.label),
                implicit: true,
            });
        }
        for saved in &self.settings.machines {
            let Some(url) = machine_url(&saved.target, &self.page) else { continue };
            configs.push(MachineConfig { id: saved.id.clone(), target: saved.target.clone(), url, label: saved.label.clone(), implicit: false });
        }
        let mut seen = HashSet::new();
        for config in configs {
            if seen.insert(config.url.clone()) {
                self.add_machine(config);
            }
        }
        self.events.push(StoreEvent::Machines);
        self.pump();
    }

    pub fn add_machine(&mut self, config: MachineConfig) {
        if self.machine(&config.id).is_some() {
            return;
        }
        let mut link = Link::new(&config.id, &config.url, &self.settings.client_id, self.platform.clone());
        link.token = self.settings.token_for(&config.target).cloned();
        link.relay = self.page.relay;
        link.connect();
        self.machines.push(Machine {
            id: config.id,
            target: config.target,
            url: config.url,
            label: config.label,
            implicit: config.implicit,
            status: MachineStatus::Connecting,
            info: None,
            threads: Vec::new(),
            projects: None,
            keep_awake: None,
            error: None,
            link,
        });
        self.pump();
    }

    pub fn drop_machine(&mut self, id: &str) {
        let Some(machine) = self.machine_mut(id) else { return };
        machine.link.close();
        self.pump();
        self.machines.retain(|machine| machine.id != id);
        self.creations.remove(id);
        self.threads.retain(|key, _| key.machine_id != id);
        self.timelines.retain(|key, _| key.machine_id != id);
        self.events.push(StoreEvent::Machines);
    }

    pub fn machine(&self, id: &str) -> Option<&Machine> {
        self.machines.iter().find(|machine| machine.id == id)
    }

    fn machine_mut(&mut self, id: &str) -> Option<&mut Machine> {
        self.machines.iter_mut().find(|machine| machine.id == id)
    }

    pub fn machine_of(&self, key: &ThreadKey) -> Option<&Machine> {
        self.machine(&key.machine_id)
    }

    pub fn thread(&self, key: &ThreadKey) -> Option<&ThreadState> {
        self.threads.get(key)
    }

    pub fn timeline(&self, key: &ThreadKey) -> Option<&Timeline> {
        self.timelines.get(key)
    }

    fn ensure_state(&mut self, key: &ThreadKey) -> &mut ThreadState {
        self.threads.entry(key.clone()).or_default()
    }

    fn ensure_timeline(&mut self, key: &ThreadKey) -> &mut Timeline {
        self.timelines.entry(key.clone()).or_default()
    }

    fn send_to(&mut self, machine_id: &str, message: ClientMsg) {
        if let Some(machine) = self.machine_mut(machine_id) {
            machine.link.send(message);
        }
    }

    fn timeline_changes(&mut self, key: &ThreadKey, changes: Vec<Change>) {
        if !changes.is_empty() {
            self.events.push(StoreEvent::Timeline { key: key.clone(), update: TimelineUpdate::Changes(changes) });
        }
    }

    /// Fait suivre ce que les liens ont produit : messages, statuts, envois.
    fn pump(&mut self) {
        loop {
            let mut pending = Vec::new();
            for machine in &mut self.machines {
                self.ops.extend(machine.link.ops.drain(..).map(|op| (machine.id.clone(), op)));
                pending.extend(machine.link.events.drain(..).map(|event| (machine.id.clone(), event)));
            }
            if pending.is_empty() {
                return;
            }
            for (id, event) in pending {
                self.on_link_event(&id, event);
            }
        }
    }

    // ---- entrées de la plateforme ----

    /// Passe un événement de socket au lien du poste, puis fait suivre.
    fn on_link(&mut self, machine_id: &str, deliver: impl FnOnce(&mut Link)) {
        if let Some(machine) = self.machine_mut(machine_id) {
            deliver(&mut machine.link);
        }
        self.pump();
    }

    pub fn socket_open(&mut self, machine_id: &str, socket: SocketId) {
        self.on_link(machine_id, |link| link.on_open(socket));
    }

    pub fn socket_message(&mut self, machine_id: &str, socket: SocketId, text: &str) {
        self.on_link(machine_id, |link| link.on_message(socket, text));
    }

    pub fn socket_error(&mut self, machine_id: &str, socket: SocketId) {
        self.on_link(machine_id, |link| link.on_error(socket));
    }

    pub fn socket_closed(&mut self, machine_id: &str, socket: SocketId) {
        self.on_link(machine_id, |link| link.on_close(socket));
    }

    pub fn diagnosis(&mut self, machine_id: &str, result: Diagnosis) {
        self.on_link(machine_id, |link| link.on_diagnosis(result));
    }

    /// Prochaine échéance (ms epoch) à laquelle appeler `tick`.
    pub fn next_deadline(&self) -> Option<u64> {
        let links = self.machines.iter().filter_map(|machine| machine.link.next_deadline());
        let creations = self.creations.values().filter(|creation| creation.error.is_none()).map(|creation| creation.deadline);
        links.chain(creations).min()
    }

    pub fn tick(&mut self) {
        for machine in &mut self.machines {
            machine.link.tick();
        }
        let now = self.now();
        for (machine_id, creation) in &mut self.creations {
            if creation.error.is_none() && creation.deadline <= now {
                creation.error = Some(tr!("Délai dépassé : aucune réponse de Zed."));
                self.events.push(StoreEvent::Creating { machine_id: machine_id.clone() });
            }
        }
        self.pump();
    }

    // ---- événements des liens ----

    fn on_link_event(&mut self, machine_id: &str, event: LinkEvent) {
        match event {
            LinkEvent::Status(status) => {
                let Some(machine) = self.machine_mut(machine_id) else { return };
                machine.status = match status {
                    Status::Idle => MachineStatus::Idle,
                    Status::Connecting => MachineStatus::Connecting,
                    Status::Online => MachineStatus::Online,
                    Status::Offline => MachineStatus::Offline,
                };
                // `Connecting` : l'erreur décrivait la connexion d'avant.
                machine.error = if status == Status::Offline { machine.link.last_error.clone() } else { None };
                if status == Status::Online {
                    self.resync(machine_id);
                }
                self.events.push(StoreEvent::Machines);
            }
            LinkEvent::Message(message) => self.handle(machine_id, message),
            LinkEvent::Dropped(message) => self.dropped(machine_id, message),
        }
    }

    /// Écriture périmée pendant la coupure : l'écho local le dit, et le texte
    /// revient au brouillon — rien ne part sans que l'utilisateur le voie.
    fn dropped(&mut self, machine_id: &str, message: ClientMsg) {
        let ClientMsg::Send { thread_id, text, .. } = message else { return };
        let key = ThreadKey::new(machine_id, &thread_id);
        let echo = self.threads.get(&key).and_then(|state| {
            state.local_echoes.iter().copied().find(|id| {
                self.timelines.get(&key).and_then(|timeline| timeline.get(*id)).is_some_and(|entry| match &entry.kind {
                    EntryKind::Message(echo) => echo.pending && blocks_text(&echo.blocks).trim() == text.trim(),
                    _ => false,
                })
            })
        });
        if let Some(id) = echo {
            self.ensure_state(&key).local_echoes.retain(|echo| *echo != id);
            let change = self.ensure_timeline(&key).touch(id, mark_failed);
            self.timeline_changes(&key, change.into_iter().collect());
        }
        self.append_draft(&key, &text);
    }

    /// Liste et abonnements, après une reconnexion ou un appairage. Ce qui est
    /// passé pendant la coupure est perdu, et le rejeu du ring se superposerait
    /// à l'affiché : on repart de l'historique, comme un rechargement.
    fn resync(&mut self, machine_id: &str) {
        self.send_to(machine_id, ClientMsg::ListThreads);
        let mut keys: Vec<ThreadKey> = self
            .threads
            .iter()
            .filter(|(key, state)| key.machine_id == machine_id && state.subscribed)
            .map(|(key, _)| key.clone())
            .collect();
        keys.sort();
        for key in keys {
            // Ouvert pendant la coupure : sa demande vient de partir avec la file.
            if self.machine(machine_id).is_some_and(|machine| machine.link.subscribed_here(&key.thread_id)) {
                continue;
            }
            let state = self.ensure_state(&key);
            state.buffer.clear();
            state.history_pending = false;
            self.send_to(machine_id, ClientMsg::Subscribe { thread_id: key.thread_id.clone(), since: None });
            self.load_history(&key);
        }
    }

    fn handle(&mut self, machine_id: &str, message: ServerMsg) {
        match message {
            ServerMsg::AuthRequired { name } => {
                let Some(target) = self.machine(machine_id).map(|machine| machine.target.clone()) else { return };
                // Jeton refusé (révoqué, poste réinstallé) : il ne sert plus à rien.
                if self.settings.token_for(&target).is_some() {
                    self.settings.set_token(&target, None);
                    self.settings.persist(self.platform.as_ref());
                }
                let Some(machine) = self.machine_mut(machine_id) else { return };
                machine.link.token = None;
                machine.status = MachineStatus::Locked;
                machine.error = Some(tr!("Appairage requis."));
                if let Some(name) = name.filter(|name| !name.is_empty())
                    && (machine.implicit || machine.label.is_none())
                {
                    machine.label = Some(name);
                }
                self.events.push(StoreEvent::Machines);
            }

            ServerMsg::Paired { token } => {
                let Some(target) = self.machine(machine_id).map(|machine| machine.target.clone()) else { return };
                self.settings.set_token(&target, Some(token.clone()));
                self.settings.persist(self.platform.as_ref());
                if let Some(machine) = self.machine_mut(machine_id) {
                    machine.link.token = Some(token);
                    machine.status = MachineStatus::Online;
                    machine.error = None;
                    // Ce qui est parti avant l'appairage a été ignoré par le poste.
                    machine.link.clear_subscriptions();
                }
                self.events.push(StoreEvent::Machines);
                self.events.push(StoreEvent::Paired { machine_id: machine_id.into() });
                self.resync(machine_id);
            }

            ServerMsg::Machine(info) => {
                let Some(machine) = self.machine_mut(machine_id) else { return };
                if let Some(name) = info.name.clone().filter(|name| !name.is_empty())
                    && (machine.implicit || machine.label.is_none())
                {
                    machine.label = Some(name);
                }
                machine.info = Some(info);
                self.events.push(StoreEvent::Machines);
            }

            ServerMsg::KeepAwake(state) => {
                if let Some(machine) = self.machine_mut(machine_id) {
                    machine.keep_awake = Some(state);
                }
                self.events.push(StoreEvent::Machines);
            }

            ServerMsg::Threads { threads, projects } => {
                for summary in &threads {
                    let key = ThreadKey::new(machine_id, &summary.thread_id);
                    let state = self.ensure_state(&key);
                    let ended = state.summary.as_ref().is_some_and(ThreadSummary::busy) && !summary.busy();
                    if ended && !state.subscribed {
                        // Pastille si on ne regarde pas ce thread, jusqu'à ce qu'on l'ouvre.
                        state.unseen = true;
                    }
                    state.summary = Some(summary.clone());
                    state.life = summary.state;
                    if ended {
                        self.events.push(StoreEvent::TurnEnded(key));
                    }
                }
                if let Some(machine) = self.machine_mut(machine_id) {
                    machine.threads = threads.into_iter().filter(ThreadSummary::listed).collect();
                    machine.projects = projects;
                }
                self.events.push(StoreEvent::Threads);
            }

            ServerMsg::ThreadState(state) => self.thread_state(machine_id, state),

            ServerMsg::AcpEvent { thread_id, update, at, seq } => {
                let key = ThreadKey::new(machine_id, &thread_id);
                let state = self.ensure_state(&key);
                if state.history_pending {
                    state.buffer.push(Buffered { update, at, seq });
                    return;
                }
                self.apply_to_timeline(&key, &update, at);
                if let Some(seq) = seq {
                    self.ensure_state(&key).seq = Some(seq);
                }
            }

            ServerMsg::Files { thread_id, entries, truncated } => {
                let key = ThreadKey::new(machine_id, &thread_id);
                self.files_pending.remove(&key);
                let at = self.now();
                self.files.insert(key.clone(), FilesList { at, entries, truncated });
                self.events.push(StoreEvent::Files(key));
            }

            ServerMsg::History { thread_id, updates, complete, until } => {
                let key = ThreadKey::new(machine_id, &thread_id);
                let now = self.platform.now_iso();
                let mut timeline = Timeline::new();
                for update in &updates {
                    timeline.apply(update, &EventMeta { at: None, now: now.clone() });
                }
                let state = self.ensure_state(&key);
                state.history_complete = complete != Some(false);
                state.history_pending = false;
                state.history_error = None;
                // `until` : dernier événement que l'historique contient déjà. Ce
                // qui a été reçu en direct jusque-là ferait doublon.
                state.seq = until;
                for buffered in std::mem::take(&mut state.buffer) {
                    if until.is_some_and(|until| buffered.seq.is_some_and(|seq| seq <= until)) {
                        continue;
                    }
                    timeline.apply(&buffered.update, &EventMeta { at: buffered.at, now: now.clone() });
                    if buffered.seq.is_some() {
                        state.seq = buffered.seq;
                    }
                }
                // Les échos locaux pointaient dans l'ancienne timeline.
                state.local_echoes.clear();
                self.timelines.insert(key.clone(), timeline);
                self.events.push(StoreEvent::Timeline { key: key.clone(), update: TimelineUpdate::Reset });
                self.events.push(StoreEvent::State(key));
            }

            ServerMsg::ThreadCreated { thread_id, agent_id } => {
                let key = ThreadKey::new(machine_id, &thread_id);
                let state = self.ensure_state(&key);
                state.life = ThreadLife::Live;
                // L'historique d'un thread tout neuf est vide.
                state.history_complete = true;
                // L'app ne navigue que si elle suivait cette création — pas de
                // focus volé si l'utilisateur est parti ailleurs.
                let pending = self.creations.remove(machine_id).is_some();
                self.events.push(StoreEvent::ThreadCreated { key, agent_id, pending });
            }

            ServerMsg::PermissionResolved { thread_id, request_id, option_id, option_name, by } => {
                let key = ThreadKey::new(machine_id, &thread_id);
                let by = by.unwrap_or(ResolvedBy::Desktop);
                let changes = self.ensure_timeline(&key).resolve_permission(&request_id, option_id, option_name, Some(by), false);
                self.timeline_changes(&key, changes);
            }

            ServerMsg::ElicitationResolved { thread_id, request_id, action, by } => {
                let key = ThreadKey::new(machine_id, &thread_id);
                let by = by.unwrap_or(ResolvedBy::Desktop);
                let changes = self.ensure_timeline(&key).resolve_elicitation(&request_id, action, Some(by), false);
                self.timeline_changes(&key, changes);
            }

            ServerMsg::Error(error) => self.error(machine_id, error),

            // Réponse à `new_project` : le projet remonte par le `threads` suivant.
            ServerMsg::ProjectCreated { folder_paths } => {
                self.events.push(StoreEvent::ProjectCreated { machine_id: machine_id.into(), folder_paths });
            }

            // Accusés d'abonnement push : le réglage est déjà à jour.
            ServerMsg::PushSubscribed | ServerMsg::PushUnsubscribed | ServerMsg::Pong | ServerMsg::Unknown => {}
        }
    }

    fn thread_state(&mut self, machine_id: &str, message: ThreadStateMsg) {
        let key = ThreadKey::new(machine_id, &message.thread_id);
        let now = self.now();
        let state = self.ensure_state(&key);
        let was_busy = state.turn == Turn::Busy;
        if let Some(life) = message.state {
            state.life = life;
        }
        if let Some(turn) = message.turn {
            state.turn = turn;
        }
        if let Some(queue) = message.queue {
            state.queue = queue;
        }
        if let Some(modes) = message.modes {
            state.modes = modes;
        }
        if let Some(models) = message.models {
            state.models = models;
        }
        if let Some(options) = message.options {
            state.options = options;
        }
        if let Some(commands) = message.commands {
            state.commands = commands;
        }
        if message.current_mode_id.is_some() {
            state.current_mode_id = message.current_mode_id;
        }
        if message.current_model_id.is_some() {
            state.current_model_id = message.current_model_id;
        }
        // Départ du tour : daté par le shim (`turnSince`) ; à défaut, maintenant.
        if state.turn != Turn::Busy {
            state.turn_since = None;
        } else if message.turn_since.is_some() {
            state.turn_since = message.turn_since;
        } else if !was_busy || state.turn_since.is_none() {
            state.turn_since = Some(now);
        }
        let life = state.life;
        if let Some(summary) = &mut state.summary {
            summary.state = life;
        }
        self.events.push(StoreEvent::State(key));
        self.events.push(StoreEvent::Threads);
    }

    fn error(&mut self, machine_id: &str, error: ErrorMsg) {
        let label = self.machine(machine_id).and_then(|machine| machine.label.clone());
        let store_error = |handled: bool| StoreError {
            machine_id: machine_id.into(),
            machine_label: label.clone(),
            code: error.code.clone(),
            message: error.message.clone(),
            thread_id: error.thread_id.clone(),
            handled,
        };
        // Échec de création : callout de l'écran de création, pas un toast.
        if error.thread_id.is_none()
            && error.code == error_code::NEW_THREAD_FAILED
            && let Some(creation) = self.creations.get_mut(machine_id)
        {
            creation.error = Some(error.message.clone());
            self.events.push(StoreEvent::Creating { machine_id: machine_id.into() });
            self.events.push(StoreEvent::Error(store_error(true)));
            return;
        }
        if let Some(thread_id) = &error.thread_id {
            let key = ThreadKey::new(machine_id, thread_id);
            // Question déjà répondue ailleurs ou retirée : celle qu'on venait
            // de répondre quitte le fil.
            if error.code == error_code::ELICITATION_EXPIRED {
                let timeline = self.ensure_timeline(&key);
                let answered: Vec<String> = timeline
                    .pending_elicitations()
                    .filter(|(_, elicitation)| elicitation.pending_action.is_some())
                    .map(|(_, elicitation)| elicitation.request_id.clone())
                    .collect();
                let changes = answered
                    .iter()
                    .flat_map(|id| timeline.resolve_elicitation(id, Some(ElicitationAction::Cancel), Some(ResolvedBy::Agent), false))
                    .collect();
                self.timeline_changes(&key, changes);
            }
            if let Some(details) = &error.details {
                // Refus de l'agent avec détail ACP : callout au-dessus du composer.
                let agent_error = AgentError {
                    message: error.message.clone(),
                    code: details.get("code").cloned(),
                    data: details.get("data").cloned(),
                    prompt: error.prompt.clone(),
                    at: self.now(),
                };
                self.set_agent_error(&key, agent_error);
            } else {
                let state = self.ensure_state(&key);
                if state.history_pending {
                    state.history_pending = false;
                    state.history_error = Some(error.message.clone());
                    state.history_error_code = Some(error.code.clone()).filter(|code| !code.is_empty());
                }
            }
            self.fail_echoes(&key);
            self.events.push(StoreEvent::State(key));
        }
        self.events.push(StoreEvent::Error(store_error(false)));
    }

    fn apply_to_timeline(&mut self, key: &ThreadKey, update: &Value, at: Option<String>) {
        // Avis d'erreur d'injection : callout, pas une ligne du fil.
        if update.get("sessionUpdate").and_then(Value::as_str) == Some("zra/notice")
            && let Some(error) = update.get("error").filter(|error| error.is_object())
        {
            let agent_error = AgentError {
                message: error.get("message").and_then(Value::as_str).unwrap_or_default().to_string(),
                code: error.get("code").cloned(),
                data: error.get("data").cloned(),
                prompt: update.get("prompt").cloned(),
                at: self.now(),
            };
            self.set_agent_error(key, agent_error);
            return;
        }
        let meta = EventMeta { at, now: self.platform.now_iso() };
        let changes = self.ensure_timeline(key).apply(update, &meta);
        self.reconcile_local_echo(key, update);
        self.timeline_changes(key, changes);
    }

    /// Erreur d'agent : la saisie refusée revient au brouillon, retry la renvoie.
    fn set_agent_error(&mut self, key: &ThreadKey, error: AgentError) {
        let text = prompt_text(error.prompt.as_ref());
        self.ensure_state(key).agent_error = Some(error);
        self.fail_echoes(key);
        if !text.trim().is_empty() {
            self.append_draft(key, &text);
        }
        self.events.push(StoreEvent::State(key.clone()));
    }

    /// Le message réel rejoué par l'agent remplace l'écho local. Avec des
    /// mentions @, l'écho (liens) diffère des blocs rejoués (resources) : on
    /// compare aussi sous forme réduite, liens et resources → noms.
    fn reconcile_local_echo(&mut self, key: &ThreadKey, update: &Value) {
        let kind = update.get("sessionUpdate").or_else(|| update.get("type")).and_then(Value::as_str);
        if kind != Some("user_message_chunk") {
            return;
        }
        let Some(state) = self.threads.get(key).filter(|state| !state.local_echoes.is_empty()) else { return };
        let Some(timeline) = self.timelines.get(key) else { return };
        let Some(real) = timeline.entries.iter().rev().find_map(|entry| match &entry.kind {
            EntryKind::Message(message) if message.role == Role::User && !message.local => Some(message),
            _ => None,
        }) else {
            return;
        };
        let real_text = blocks_text(&real.blocks).trim().to_string();
        let real_match = blocks_match_text(&real.blocks).trim().to_string();
        let found = state.local_echoes.iter().copied().find(|id| {
            let Some(EntryKind::Message(echo)) = timeline.get(*id).map(|entry| &entry.kind) else { return false };
            let echo_text = blocks_text(&echo.blocks).trim().to_string();
            real_text.starts_with(&echo_text) || real_match.starts_with(&mention_names(&echo_text))
        });
        let Some(id) = found else { return };
        self.ensure_state(key).local_echoes.retain(|echo| *echo != id);
        if self.ensure_timeline(key).remove(id) {
            self.events.push(StoreEvent::Timeline { key: key.clone(), update: TimelineUpdate::Removed(vec![id]) });
        }
    }

    /// Le daemon a refusé l'écriture : les messages en attente ne partiront
    /// pas. Ils le disent, au lieu de rester « en cours d'envoi » pour toujours.
    fn fail_echoes(&mut self, key: &ThreadKey) {
        let Some(echoes) = self.threads.get_mut(key).map(|state| std::mem::take(&mut state.local_echoes)) else { return };
        let timeline = self.ensure_timeline(key);
        let mut changes = Vec::new();
        let mut kept = Vec::new();
        for id in echoes {
            let pending = matches!(timeline.get(id).map(|entry| &entry.kind), Some(EntryKind::Message(echo)) if echo.pending);
            if !pending {
                kept.push(id);
                continue;
            }
            changes.extend(timeline.touch(id, mark_failed));
        }
        self.ensure_state(key).local_echoes = kept;
        self.timeline_changes(key, changes);
    }

    // ---- brouillons du composer ----
    //
    // Un par thread, persistés : on quitte un thread, on y revient, le texte
    // commencé est toujours là — même si le navigateur a déchargé la page.

    pub fn draft(&self, key: &ThreadKey) -> &str {
        self.drafts.get(&key.to_string()).map(String::as_str).unwrap_or("")
    }

    pub fn set_draft(&mut self, key: &ThreadKey, text: &str) {
        if text.is_empty() {
            self.drafts.remove(&key.to_string());
        } else {
            self.drafts.insert(key.to_string(), text.to_string());
        }
        match serde_json::to_string(&self.drafts) {
            Ok(json) => self.platform.storage_set(DRAFTS_KEY, &json),
            Err(error) => log::error!("[store] brouillons non enregistrés ({error})"),
        }
    }

    fn append_draft(&mut self, key: &ThreadKey, text: &str) {
        let draft = self.draft(key);
        let next = if draft.is_empty() { text.to_string() } else { format!("{draft}\n{text}") };
        self.set_draft(key, &next);
        self.events.push(StoreEvent::Draft(key.clone()));
    }

    // ---- réglages ----

    /// Modifie et persiste les réglages.
    pub fn update_settings(&mut self, modify: impl FnOnce(&mut Settings)) {
        modify(&mut self.settings);
        self.settings.persist(self.platform.as_ref());
    }

    // ---- actions ----

    pub fn open_thread(&mut self, key: &ThreadKey) {
        self.ensure_state(key).unseen = false;
        if self.machine(&key.machine_id).is_none() {
            return;
        }
        let state = self.ensure_state(key);
        if !state.subscribed {
            state.subscribed = true;
            // Timeline déjà en mémoire : seulement la suite, pas un second rejeu du ring.
            let since = if state.history_complete { state.seq } else { None };
            self.send_to(&key.machine_id, ClientMsg::Subscribe { thread_id: key.thread_id.clone(), since });
        }
        self.ensure_timeline(key);
        let state = self.ensure_state(key);
        if !state.history_complete && !state.history_pending {
            self.load_history(key);
        }
        self.pump();
    }

    pub fn load_history(&mut self, key: &ThreadKey) {
        if self.machine(&key.machine_id).is_none() || self.ensure_state(key).history_pending {
            return;
        }
        let state = self.ensure_state(key);
        state.history_pending = true;
        state.history_error = None;
        self.events.push(StoreEvent::State(key.clone()));
        self.send_to(&key.machine_id, ClientMsg::LoadHistory { thread_id: key.thread_id.clone() });
        self.pump();
    }

    pub fn close_thread(&mut self, key: &ThreadKey) {
        let Some(state) = self.threads.get_mut(key).filter(|state| state.subscribed) else { return };
        state.subscribed = false;
        self.send_to(&key.machine_id, ClientMsg::Unsubscribe { thread_id: key.thread_id.clone() });
        self.pump();
    }

    pub fn send_message(&mut self, key: &ThreadKey, text: &str, mode: SendMode) {
        let trimmed = text.trim();
        if trimmed.is_empty() || self.machine(&key.machine_id).is_none() {
            return;
        }
        let timeline = self.ensure_timeline(key);
        // Les avis éphémères (« Tour interrompu ») s'effacent à l'envoi suivant.
        let fading: Vec<EntryId> = timeline
            .entries
            .iter()
            .filter(|entry| matches!(&entry.kind, EntryKind::Notice(notice) if notice.until_send && !notice.dismissed))
            .map(|entry| entry.id)
            .collect();
        let echo = timeline.push_local_user(trimmed, None);
        let mut changes = vec![Change::Add(echo)];
        for id in fading {
            changes.extend(timeline.touch(id, dismiss_notice));
        }
        let state = self.ensure_state(key);
        state.local_echoes.push(echo);
        state.agent_error = None;
        self.events.push(StoreEvent::State(key.clone()));
        self.timeline_changes(key, changes);
        self.send_to(&key.machine_id, ClientMsg::Send { thread_id: key.thread_id.clone(), text: trimmed.to_string(), mode });
        self.pump();
    }

    /// `option` : `mode`, `model`, ou l'`id` d'une option de l'agent.
    pub fn set_option(&mut self, key: &ThreadKey, option: &str, value: Value) {
        if self.machine(&key.machine_id).is_none() {
            return;
        }
        let message = ClientMsg::SetOption { thread_id: key.thread_id.clone(), key: option.to_string(), value: value.clone() };
        self.send_to(&key.machine_id, message);
        let state = self.ensure_state(key);
        match option {
            option_key::MODE => state.current_mode_id = value.as_str().map(str::to_string),
            option_key::MODEL => state.current_model_id = value.as_str().map(str::to_string),
            _ => {
                if let Some(session_option) = state.options.iter_mut().find(|session_option| session_option.id == option) {
                    session_option.current_value = value;
                }
            }
        }
        self.events.push(StoreEvent::State(key.clone()));
        self.pump();
    }

    /// Répond à une demande de permission : l'encart se verrouille tout de
    /// suite ; le daemon confirme par `permission_resolved`.
    pub fn respond_permission(&mut self, key: &ThreadKey, request_id: &str, option_id: &str) {
        if self.machine(&key.machine_id).is_none() {
            return;
        }
        let timeline = self.ensure_timeline(key);
        // Déjà tranchée, ou réponse déjà en vol : un second appui ne renvoie rien.
        if timeline.find_permission(request_id).is_some_and(|permission| permission.resolved || permission.pending_option_id.is_some()) {
            return;
        }
        let changes = timeline.resolve_permission(request_id, Some(option_id.into()), None, None, true);
        self.timeline_changes(key, changes);
        let message =
            ClientMsg::RespondPermission { thread_id: key.thread_id.clone(), request_id: request_id.into(), option_id: option_id.into() };
        self.send_to(&key.machine_id, message);
        self.pump();
    }

    /// Répond à une question de l'agent : `Accept` avec les réponses, `Decline`
    /// ou `Cancel`. La carte se verrouille ; le daemon confirme.
    pub fn respond_elicitation(&mut self, key: &ThreadKey, request_id: &str, action: ElicitationAction, content: Option<Value>) {
        if self.machine(&key.machine_id).is_none() {
            return;
        }
        let timeline = self.ensure_timeline(key);
        if !timeline.find_elicitation(request_id).is_some_and(|elicitation| !elicitation.resolved && elicitation.pending_action.is_none()) {
            return;
        }
        let changes = timeline.resolve_elicitation(request_id, Some(action), None, true);
        self.timeline_changes(key, changes);
        let content = (action == ElicitationAction::Accept).then(|| content.unwrap_or_else(|| serde_json::json!({})));
        let message = ClientMsg::RespondElicitation { thread_id: key.thread_id.clone(), request_id: request_id.into(), action, content };
        self.send_to(&key.machine_id, message);
        self.pump();
    }

    /// Coupe le tour en cours sans rien envoyer.
    pub fn interrupt(&mut self, key: &ThreadKey) {
        self.send_to(&key.machine_id, ClientMsg::Interrupt { thread_id: key.thread_id.clone() });
        self.pump();
    }

    /// Le titre demandé s'affiche tout de suite ; celui normalisé par l'agent
    /// revient dans le `threads` rediffusé.
    pub fn rename_thread(&mut self, key: &ThreadKey, title: &str) {
        let clean = title.trim();
        if clean.is_empty() || self.machine(&key.machine_id).is_none() {
            return;
        }
        if let Some(summary) = self.threads.get_mut(key).and_then(|state| state.summary.as_mut()) {
            summary.title = clean.to_string();
            summary.title_overridden = true;
            self.events.push(StoreEvent::Threads);
        }
        self.send_to(&key.machine_id, ClientMsg::RenameThread { thread_id: key.thread_id.clone(), title: clean.to_string() });
        self.pump();
    }

    /// Définitif : la confirmation est à la charge de l'appelant.
    pub fn delete_thread(&mut self, key: &ThreadKey) {
        self.send_to(&key.machine_id, ClientMsg::DeleteThread { thread_id: key.thread_id.clone() });
        self.pump();
    }

    /// Nouvelle session d'agent, dans un projet (dossiers d'un thread
    /// existant). L'écran de création attend `thread_created`, ou l'échec.
    pub fn new_thread(&mut self, machine_id: &str, agent_id: &str, folder_paths: Option<Vec<String>>, project_name: Option<String>) {
        if self.machine(machine_id).is_none() {
            return;
        }
        let folder_paths = folder_paths.filter(|paths| !paths.is_empty());
        let project_name = project_name.filter(|_| folder_paths.is_some());
        self.start_creation(machine_id, agent_id, folder_paths.clone(), project_name);
        self.send_to(machine_id, ClientMsg::NewThread { agent_id: agent_id.into(), folder_paths });
        self.pump();
    }

    /// Réessaie après un échec : mêmes agent et projet.
    pub fn retry_creation(&mut self, machine_id: &str) {
        let Some(creation) = self.creations.get(machine_id).cloned() else { return };
        self.new_thread(machine_id, &creation.agent_id, creation.folder_paths, creation.project_name);
    }

    pub fn dismiss_creation(&mut self, machine_id: &str) {
        self.creations.remove(machine_id);
        self.events.push(StoreEvent::Creating { machine_id: machine_id.into() });
    }

    fn start_creation(&mut self, machine_id: &str, agent_id: &str, folder_paths: Option<Vec<String>>, project_name: Option<String>) {
        let deadline = self.now() + CREATION_TIMEOUT_MS;
        let creation = Creation { agent_id: agent_id.into(), folder_paths, project_name, error: None, deadline };
        self.creations.insert(machine_id.into(), creation);
        self.events.push(StoreEvent::Creating { machine_id: machine_id.into() });
    }

    /// Crée un dossier de projet sur le poste et l'ouvre dans Zed.
    pub fn new_project(&mut self, machine_id: &str, name: &str, parent: &str) {
        self.send_to(machine_id, ClientMsg::NewProject { name: name.into(), parent: parent.into() });
        self.pump();
    }

    pub fn cancel_queued(&mut self, key: &ThreadKey, queue_id: &str) {
        self.send_to(&key.machine_id, ClientMsg::CancelQueued { thread_id: key.thread_id.clone(), queue_id: queue_id.into() });
        self.pump();
    }

    /// L'état vit côté daemon et revient par `keep_awake` : rien d'optimiste.
    pub fn set_keep_awake(&mut self, machine_id: &str, mode: KeepAwakeMode) {
        self.send_to(machine_id, ClientMsg::SetKeepAwake { mode });
        self.pump();
    }

    /// Retour au premier plan ou réseau revenu : le contexte réseau est neuf,
    /// le backoff hérité de l'arrière-plan est un faux ami.
    pub fn refresh_all(&mut self) {
        for machine in &mut self.machines {
            match machine.status {
                MachineStatus::Online => {
                    machine.link.send(ClientMsg::ListThreads);
                }
                MachineStatus::Locked => {}
                _ => machine.link.wake(true),
            }
        }
        self.pump();
    }

    /// Échange le code affiché par le poste contre un jeton.
    pub fn pair(&mut self, machine_id: &str, code: &str) {
        let code: String = code.chars().filter(char::is_ascii_digit).collect();
        let label = device_label(&self.platform.user_agent());
        self.send_to(machine_id, ClientMsg::Pair { code, label });
        self.pump();
    }

    pub fn dismiss_agent_error(&mut self, key: &ThreadKey) {
        if let Some(state) = self.threads.get_mut(key).filter(|state| state.agent_error.is_some()) {
            state.agent_error = None;
            self.events.push(StoreEvent::State(key.clone()));
        }
    }

    /// Renvoie le prompt refusé.
    pub fn retry_agent_error(&mut self, key: &ThreadKey) {
        let Some(state) = self.threads.get_mut(key) else { return };
        let Some(prompt) = state.agent_error.as_ref().and_then(|error| error.prompt.clone()) else { return };
        state.agent_error = None;
        self.events.push(StoreEvent::State(key.clone()));
        self.send_message(key, &prompt_text(Some(&prompt)), self.settings.default_send_mode);
    }

    pub fn clear_history_error(&mut self, key: &ThreadKey) {
        if let Some(state) = self.threads.get_mut(key).filter(|state| state.history_error.is_some()) {
            state.history_error = None;
            state.history_error_code = None;
            self.events.push(StoreEvent::State(key.clone()));
        }
    }

    /// Ferme le callout d'un avis (l'entrée reste, marquée fermée).
    pub fn dismiss_notice(&mut self, key: &ThreadKey, id: EntryId) {
        let Some(timeline) = self.timelines.get_mut(key) else { return };
        if !matches!(timeline.get(id).map(|entry| &entry.kind), Some(EntryKind::Notice(notice)) if !notice.dismissed) {
            return;
        }
        let change = timeline.touch(id, dismiss_notice);
        self.timeline_changes(key, change.into_iter().collect());
    }

    /// Entrées du menu @ ; redemandées au daemon si périmées.
    pub fn files_for(&mut self, key: &ThreadKey) -> Vec<FileEntry> {
        let now = self.now();
        let stale = self.files.get(key).is_none_or(|files| now.saturating_sub(files.at) > FILES_TTL_MS);
        let online = self.machine(&key.machine_id).is_some_and(|machine| machine.status == MachineStatus::Online);
        if stale && online && self.files_pending.insert(key.clone()) {
            self.send_to(&key.machine_id, ClientMsg::Files { thread_id: key.thread_id.clone() });
            self.pump();
        }
        self.files.get(key).map(|files| files.entries.clone()).unwrap_or_default()
    }

    /// Agent du thread s'il n'est **pas** une entrée ZRA du poste (`wraps`) :
    /// son thread fermé est en lecture seule. Un thread vivant reste inscriptible.
    pub fn foreign_agent(&self, key: &ThreadKey) -> Option<String> {
        let state = self.threads.get(key)?;
        foreign_agent_of(self.machine_of(key)?, state.summary.as_ref()?, state.life)
    }

    /// Tous les threads listés, tous postes confondus.
    pub fn all_threads(&self) -> impl Iterator<Item = (&Machine, &ThreadSummary, ThreadKey)> {
        self.machines.iter().flat_map(|machine| {
            machine.threads.iter().map(move |summary| (machine, summary, ThreadKey::new(&machine.id, &summary.thread_id)))
        })
    }
}

/// Même règle, sur une ligne de la liste.
pub fn foreign_agent_of(machine: &Machine, thread: &ThreadSummary, life: ThreadLife) -> Option<String> {
    let agent_id = thread.agent_id.as_ref()?;
    let agents = machine.info.as_ref()?.agents.as_ref()?;
    if life == ThreadLife::Live || agents.iter().any(|agent| &agent.id == agent_id && agent.wraps.is_some()) {
        return None;
    }
    Some(agent_id.clone())
}

fn mark_failed(kind: &mut EntryKind) {
    if let EntryKind::Message(message) = kind {
        message.pending = false;
        message.failed = true;
    }
}

fn dismiss_notice(kind: &mut EntryKind) {
    if let EntryKind::Notice(notice) = kind {
        notice.dismissed = true;
    }
}

/// Texte d'un prompt refusé : chaîne, ou blocs.
fn prompt_text(prompt: Option<&Value>) -> String {
    match prompt {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks_text(blocks),
        _ => String::new(),
    }
}

/// Blocs rejoués réduits comme l'écho : une resource compte pour son nom.
fn blocks_match_text(blocks: &[Value]) -> String {
    blocks
        .iter()
        .map(|block| match block.get("type").and_then(Value::as_str) {
            Some("resource_link") => block
                .get("name")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| uri_name(block.get("uri").and_then(Value::as_str).unwrap_or(""))),
            Some("resource") => {
                uri_name(block.get("resource").and_then(|resource| resource.get("uri")).and_then(Value::as_str).unwrap_or(""))
            }
            _ => block_text(block),
        })
        .collect()
}

/// Nom de l'appareil, tel que `npm run pair` le listera : « Android · Chrome ».
pub fn device_label(user_agent: &str) -> String {
    let os = if user_agent.contains("Android") {
        "Android".to_string()
    } else if user_agent.contains("iPhone") || user_agent.contains("iPad") {
        "iOS".into()
    } else if user_agent.contains("Windows") {
        "Windows".into()
    } else if user_agent.contains("Mac") {
        "macOS".into()
    } else if user_agent.contains("Linux") {
        "Linux".into()
    } else {
        tr!("Appareil")
    };
    let browser = if user_agent.contains("Edg/") {
        Some("Edge")
    } else if user_agent.contains("Firefox/") {
        Some("Firefox")
    } else if user_agent.contains("Chrome/") {
        Some("Chrome")
    } else if user_agent.contains("Safari/") {
        Some("Safari")
    } else {
        None
    };
    match browser {
        Some(browser) => format!("{os} · {browser}"),
        None => os,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakePlatform;
    use serde_json::json;

    fn thread_key() -> ThreadKey {
        ThreadKey::new(ORIGIN_MACHINE_ID, "t1")
    }

    /// Store connecté à un poste implicite (page servie par un daemon).
    fn online() -> (Store, Rc<FakePlatform>, SocketId) {
        let platform = Rc::new(FakePlatform::default());
        platform.now.set(1_000_000);
        let page = Page {
            protocol: "http:".into(),
            hostname: "10.0.0.2".into(),
            port: "7777".into(),
            origin: "http://10.0.0.2:7777".into(),
            daemon_origin: true,
            ..Default::default()
        };
        let mut store = Store::new(platform.clone(), page);
        store.init();
        let socket = store
            .ops
            .iter()
            .find_map(|(_, op)| if let SocketOp::Open { socket, .. } = op { Some(*socket) } else { None })
            .expect("socket ouverte");
        store.socket_open(ORIGIN_MACHINE_ID, socket);
        store.ops.clear();
        store.events.clear();
        (store, platform, socket)
    }

    fn sent(store: &mut Store) -> Vec<Value> {
        store
            .ops
            .drain(..)
            .filter_map(|(_, op)| if let SocketOp::Send { text, .. } = op { serde_json::from_str(&text).ok() } else { None })
            .collect()
    }

    fn recv(store: &mut Store, socket: SocketId, message: Value) {
        store.socket_message(ORIGIN_MACHINE_ID, socket, &message.to_string());
    }

    fn user_chunk(text: &str) -> Value {
        json!({ "sessionUpdate": "user_message_chunk", "content": { "type": "text", "text": text } })
    }

    #[test]
    fn connexion_puis_liste() {
        let (mut store, _, socket) = online();
        assert_eq!(store.machines[0].status, MachineStatus::Online);
        recv(&mut store, socket, json!({ "type": "machine", "name": "DESK" }));
        recv(
            &mut store,
            socket,
            json!({ "type": "threads", "threads": [
                { "threadId": "t1", "sessionId": "s", "agentId": "claude-acp", "folderPaths": ["/w"], "state": "live" },
                { "threadId": "t2", "state": "unknown" },
            ]}),
        );
        assert_eq!(store.machines[0].label.as_deref(), Some("DESK"));
        assert_eq!(store.all_threads().count(), 1);
        assert!(store.events.contains(&StoreEvent::Threads));
    }

    #[test]
    fn ouverture_historique_et_tampon() {
        let (mut store, _, socket) = online();
        let key = thread_key();
        store.open_thread(&key);
        let out = sent(&mut store);
        assert_eq!(out[0], json!({ "type": "subscribe", "threadId": "t1" }));
        assert_eq!(out[1], json!({ "type": "load_history", "threadId": "t1" }));
        // Le rejeu du ring arrive pendant le chargement : tamponné.
        recv(&mut store, socket, json!({ "type": "acp_event", "threadId": "t1", "seq": 4, "update": user_chunk("ancien") }));
        recv(&mut store, socket, json!({ "type": "acp_event", "threadId": "t1", "seq": 5, "at": "x", "update": user_chunk("nouveau") }));
        assert!(store.timeline(&key).unwrap().entries.is_empty());
        recv(&mut store, socket, json!({ "type": "history", "threadId": "t1", "updates": [user_chunk("ancien")], "complete": true, "until": 4 }));
        let timeline = store.timeline(&key).unwrap();
        assert_eq!(timeline.entries.len(), 2, "le doublon (seq ≤ until) est écarté");
        assert_eq!(store.thread(&key).unwrap().seq, Some(5));

        // Retour sur le thread : seulement la suite.
        store.close_thread(&key);
        store.open_thread(&key);
        let out = sent(&mut store);
        assert_eq!(out.last().unwrap(), &json!({ "type": "subscribe", "threadId": "t1", "since": 5 }));
    }

    #[test]
    fn echo_local_remplace_par_le_message_reel() {
        let (mut store, _, socket) = online();
        let key = thread_key();
        store.send_message(&key, "  voir [@a.rs](file:///w/a.rs)  ", SendMode::Queue);
        assert_eq!(sent(&mut store)[0]["text"], "voir [@a.rs](file:///w/a.rs)");
        assert_eq!(store.timeline(&key).unwrap().entries.len(), 1);
        let replay = json!({ "sessionUpdate": "user_message_chunk", "content": [
            { "type": "text", "text": "voir " }, { "type": "resource", "resource": { "uri": "file:///w/a.rs", "text": "fn main" } },
        ]});
        recv(&mut store, socket, json!({ "type": "acp_event", "threadId": "t1", "update": replay }));
        let timeline = store.timeline(&key).unwrap();
        assert_eq!(timeline.entries.len(), 1);
        assert!(matches!(&timeline.entries[0].kind, EntryKind::Message(message) if !message.local));
        assert!(store.events.iter().any(|event| matches!(event, StoreEvent::Timeline { update: TimelineUpdate::Removed(_), .. })));
    }

    #[test]
    fn ecriture_perimee_rendue_au_brouillon() {
        let (mut store, platform, socket) = online();
        let key = thread_key();
        store.socket_closed(ORIGIN_MACHINE_ID, socket);
        store.send_message(&key, "rm -rf build", SendMode::Queue);
        platform.advance(20_000);
        store.tick();
        let socket = store.ops.iter().find_map(|(_, op)| if let SocketOp::Open { socket, .. } = op { Some(*socket) } else { None }).unwrap();
        store.socket_open(ORIGIN_MACHINE_ID, socket);
        assert_eq!(store.draft(&key), "rm -rf build");
        let timeline = store.timeline(&key).unwrap();
        assert!(matches!(&timeline.entries[0].kind, EntryKind::Message(message) if message.failed && !message.pending));
        assert!(sent(&mut store).iter().all(|message| message["type"] != "send"));
    }

    #[test]
    fn refus_de_l_agent_en_callout() {
        let (mut store, _, socket) = online();
        let key = thread_key();
        store.send_message(&key, "salut", SendMode::Queue);
        recv(
            &mut store,
            socket,
            json!({ "type": "error", "code": "inject_failed", "message": "refusé", "threadId": "t1",
                    "details": { "code": -32000 }, "prompt": "salut" }),
        );
        let state = store.thread(&key).unwrap();
        assert_eq!(state.agent_error.as_ref().unwrap().code, Some(json!(-32000)));
        assert_eq!(store.draft(&key), "salut");
        assert!(store.events.iter().any(|event| matches!(event, StoreEvent::Error(error) if !error.handled)));
    }

    #[test]
    fn question_expiree_retiree_du_fil() {
        let (mut store, _, socket) = online();
        let key = thread_key();
        let question = json!({ "sessionUpdate": "zra/elicitation", "requestId": "q1", "message": "?" });
        recv(&mut store, socket, json!({ "type": "acp_event", "threadId": "t1", "update": question }));
        store.respond_elicitation(&key, "q1", ElicitationAction::Accept, None);
        assert_eq!(
            sent(&mut store)[0],
            json!({ "type": "respond_elicitation", "threadId": "t1", "requestId": "q1", "action": "accept", "content": {} })
        );
        recv(&mut store, socket, json!({ "type": "error", "code": "elicitation_expired", "message": "trop tard", "threadId": "t1" }));
        let answered = store.timeline(&key).unwrap().find_elicitation("q1").unwrap();
        assert_eq!((answered.resolved, answered.action, answered.by), (true, Some(ElicitationAction::Cancel), Some(ResolvedBy::Agent)));
    }

    #[test]
    fn garde_eveille() {
        let (mut store, _, socket) = online();
        store.set_keep_awake(ORIGIN_MACHINE_ID, KeepAwakeMode::FourHours);
        assert_eq!(sent(&mut store)[0], json!({ "type": "set_keep_awake", "mode": "4h" }));
        recv(&mut store, socket, json!({ "type": "keep_awake", "mode": "2d", "active": true }));
        let keep_awake = store.machines[0].keep_awake.as_ref().unwrap();
        assert_eq!((keep_awake.mode, keep_awake.active), (KeepAwakeMode::Off, true), "mode inconnu lu comme Off");
    }

    #[test]
    fn appairage() {
        let (mut store, platform, socket) = online();
        recv(&mut store, socket, json!({ "type": "auth_required", "name": "DESK" }));
        assert_eq!(store.machines[0].status, MachineStatus::Locked);
        store.pair(ORIGIN_MACHINE_ID, "123 456");
        assert_eq!(sent(&mut store)[0], json!({ "type": "pair", "code": "123456", "label": "Android · Chrome" }));
        recv(&mut store, socket, json!({ "type": "paired", "token": "tok", "clientId": "c" }));
        assert_eq!(store.machines[0].status, MachineStatus::Online);
        assert_eq!(sent(&mut store)[0], json!({ "type": "list_threads" }));
        assert!(Settings::load(platform.as_ref()).tokens.values().any(|token| token == "tok"));
    }

    #[test]
    fn creation_de_thread_et_delai() {
        let (mut store, platform, socket) = online();
        store.new_thread(ORIGIN_MACHINE_ID, "claude-zra", Some(vec!["/w".into()]), Some("w".into()));
        assert_eq!(sent(&mut store)[0], json!({ "type": "new_thread", "agentId": "claude-zra", "folderPaths": ["/w"] }));
        platform.advance(CREATION_TIMEOUT_MS);
        store.tick();
        assert!(store.creations[ORIGIN_MACHINE_ID].error.is_some());
        store.retry_creation(ORIGIN_MACHINE_ID);
        recv(&mut store, socket, json!({ "type": "thread_created", "threadId": "t9" }));
        let created = StoreEvent::ThreadCreated { key: ThreadKey::new(ORIGIN_MACHINE_ID, "t9"), agent_id: None, pending: true };
        assert!(store.events.contains(&created));
        assert!(store.creations.is_empty());
    }

    #[test]
    fn fin_de_tour_non_vue() {
        let (mut store, _, socket) = online();
        let key = thread_key();
        let thread = |turn: Option<&str>| json!({ "type": "threads", "threads": [
            { "threadId": "t1", "sessionId": "s", "agentId": "a", "folderPaths": ["/w"], "state": "live", "turn": turn } ]});
        recv(&mut store, socket, thread(Some("busy")));
        recv(&mut store, socket, thread(None));
        assert!(store.events.contains(&StoreEvent::TurnEnded(key.clone())));
        assert!(store.thread(&key).unwrap().unseen);
        store.open_thread(&key);
        assert!(!store.thread(&key).unwrap().unseen);
    }

    #[test]
    fn brouillons_sous_la_cle_de_la_pwa() {
        let (mut store, platform, _) = online();
        store.set_draft(&thread_key(), "à finir");
        assert_eq!(platform.storage_get(DRAFTS_KEY).as_deref(), Some(r#"{"origin/t1":"à finir"}"#));
    }

    #[test]
    fn etiquette_d_appareil() {
        assert_eq!(device_label("Mozilla/5.0 (Windows NT 10.0) Chrome/130 Edg/130"), "Windows · Edge");
        assert_eq!(device_label("Mozilla/5.0 (iPhone) Safari/605"), "iOS · Safari");
    }
}
