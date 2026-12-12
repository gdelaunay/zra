//! Connexion à un poste : un WebSocket, reconnexion à backoff (port de
//! `link.js`). Machine à états pure : la plateforme ouvre les sockets et
//! rapporte leurs événements (`on_open`, `on_message`…), appelle `tick` à
//! l'échéance de `next_deadline`, et exécute les [`SocketOp`] déposées.

use std::collections::{HashSet, VecDeque};
use std::rc::Rc;

use crate::Platform;
use crate::protocol::{ClientMsg, ServerMsg, error_code};
use crate::tr;

const BACKOFF_MS: [u64; 6] = [1000, 2000, 4000, 8000, 16000, 30000];
/// Au-delà du backoff court : un poste mort est retenté à ce rythme, pas plus.
const LONG_BACKOFF_MS: u64 = 60_000;
/// Aléa ajouté à chaque délai : les postes ne se reconnectent pas tous en même temps.
const BACKOFF_JITTER_MS: f64 = 300.0;
/// Le WebSocket ne dit pas pourquoi il échoue : après ce nombre d'échecs de
/// suite, un GET sur la même adresse tranche (réseau, proxy, refus)…
const DIAGNOSE_AFTER_FAILURES: u32 = 3;
/// … puis à nouveau tous les tant d'échecs.
const DIAGNOSE_EVERY_FAILURES: u32 = 5;
/// Filet anti-bloqué-infini : un handshake qui ne finit jamais (proxy qui
/// retient la connexion) ne déclenche ni ouverture ni fermeture. Généreux à
/// dessein : un faux positif coûte une connexion lente mais légitime.
const CONNECT_TIMEOUT_MS: u64 = 15_000;
/// Un `ping` applicatif à cet intervalle : le navigateur n'expose pas ceux du protocole.
const HEARTBEAT_MS: u64 = 15_000;
/// Sans aucune trame reçue dans ce délai après un `ping`, la connexion est morte.
const PONG_TIMEOUT_MS: u64 = 6_000;
/// Au retour au premier plan, on veut savoir vite.
const PROBE_TIMEOUT_MS: u64 = 3_000;
/// Silence au-delà duquel une connexion « ouverte » est suspecte avant un envoi.
const STALE_MS: u64 = HEARTBEAT_MS + PONG_TIMEOUT_MS;
/// File hors ligne : les lectures se rejouent toujours ; les écritures
/// périment. Un « supprime le dossier build » tapé dans le métro ne doit pas
/// partir deux heures plus tard : il revient au composeur (`Dropped`).
const WRITE_TTL_MS: u64 = 10_000;
const PENDING_MAX: usize = 100;

pub type SocketId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Idle,
    Connecting,
    Online,
    Offline,
}

/// Ce que la plateforme doit faire.
#[derive(Clone, Debug, PartialEq)]
pub enum SocketOp {
    Open { socket: SocketId, url: String },
    Send { socket: SocketId, text: String },
    /// Fermer sans rapporter d'événement : la socket est déjà abandonnée.
    Close { socket: SocketId },
    /// GET sur l'adresse du poste, résultat par `on_diagnosis`.
    Diagnose { url: String },
}

#[derive(Clone, Debug)]
pub enum LinkEvent {
    Status(Status),
    Message(ServerMsg),
    /// Écriture périmée pendant la coupure : elle ne partira pas.
    Dropped(ClientMsg),
}

/// Résultat du GET de diagnostic.
#[derive(Clone, Copy, Debug)]
pub enum Diagnosis {
    Http(u16),
    Unreachable,
}

struct Socket {
    id: SocketId,
    open: bool,
}

pub struct Link {
    pub id: String,
    pub url: String,
    client_id: String,
    /// Jeton d'appairage, présenté dans le `hello`.
    pub token: Option<String>,
    /// Servi par le relais : les diagnostics le disent.
    pub relay: bool,
    pub status: Status,
    pub last_error: Option<String>,
    /// Explication posée par le diagnostic : prime sur les messages génériques.
    diagnosis: Option<String>,
    fail_streak: u32,
    attempt: usize,
    socket: Option<Socket>,
    next_socket: SocketId,
    closed_by_us: bool,
    /// Messages en attente de connexion, avec leur heure de mise en file.
    pending: VecDeque<(ClientMsg, u64)>,
    /// Dernière trame reçue : toute trame prouve que la connexion vit.
    last_received_at: u64,
    /// Sonde en cours : les envois attendent sa réponse.
    probing: bool,
    /// Threads auxquels la connexion courante s'est abonnée.
    subscriptions: HashSet<String>,
    connect_deadline: Option<u64>,
    heartbeat_at: Option<u64>,
    pong_deadline: Option<u64>,
    retry_at: Option<u64>,
    platform: Rc<dyn Platform>,
    pub ops: Vec<SocketOp>,
    pub events: Vec<LinkEvent>,
}

/// `http(s)://poste/chemin` → `ws(s)://poste/chemin/ws`.
pub fn ws_url(base: &str) -> Option<String> {
    let mut url = url::Url::parse(base).ok()?;
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    url.set_scheme(scheme).ok()?;
    let path = format!("{}/ws", url.path().trim_end_matches('/'));
    url.set_path(&path);
    url.set_query(None);
    url.set_fragment(None);
    Some(url.to_string())
}

impl Link {
    pub fn new(id: &str, url: &str, client_id: &str, platform: Rc<dyn Platform>) -> Self {
        Self {
            id: id.into(),
            url: url.into(),
            client_id: client_id.into(),
            token: None,
            relay: false,
            status: Status::Idle,
            last_error: None,
            diagnosis: None,
            fail_streak: 0,
            attempt: 0,
            socket: None,
            next_socket: 0,
            closed_by_us: false,
            pending: VecDeque::new(),
            last_received_at: 0,
            probing: false,
            subscriptions: HashSet::new(),
            connect_deadline: None,
            heartbeat_at: None,
            pong_deadline: None,
            retry_at: None,
            platform,
            ops: Vec::new(),
            events: Vec::new(),
        }
    }

    fn now(&self) -> u64 {
        self.platform.now_ms()
    }

    pub fn connect(&mut self) {
        self.closed_by_us = false;
        if self.socket.is_some() {
            return;
        }
        self.set_status(Status::Connecting);
        let Some(url) = ws_url(&self.url) else {
            self.fail(tr!("Adresse invalide."));
            return;
        };
        log::debug!("[link] {} : connexion → {} (tentative {})", self.id, self.url, self.attempt + 1);
        self.next_socket += 1;
        let socket = self.next_socket;
        self.socket = Some(Socket { id: socket, open: false });
        self.connect_deadline = Some(self.now() + CONNECT_TIMEOUT_MS);
        self.ops.push(SocketOp::Open { socket, url });
    }

    fn is_current(&self, socket: SocketId) -> bool {
        self.socket.as_ref().is_some_and(|current| current.id == socket)
    }

    /// La socket courante, si elle est ouverte.
    fn open_socket(&self) -> Option<SocketId> {
        self.socket.as_ref().filter(|current| current.open).map(|current| current.id)
    }

    pub fn on_open(&mut self, socket: SocketId) {
        if !self.is_current(socket) {
            return;
        }
        log::debug!("[link] {} : socket ouverte", self.id);
        if let Some(current) = &mut self.socket {
            current.open = true;
        }
        self.connect_deadline = None;
        self.attempt = 0;
        self.fail_streak = 0;
        self.diagnosis = None;
        self.last_error = None;
        self.last_received_at = self.now();
        self.probing = false;
        self.subscriptions.clear();
        // `hello` d'abord : un poste qui exige l'appairage ignore tout ce qui
        // le précède. Le passage à `Online` déclenche le réabonnement (store),
        // qui doit donc arriver après.
        let hello = ClientMsg::Hello { client_id: self.client_id.clone(), token: self.token.clone() };
        self.ops.push(SocketOp::Send { socket, text: hello.to_json() });
        self.flush();
        self.heartbeat_at = Some(self.now() + HEARTBEAT_MS);
        self.set_status(Status::Online);
    }

    pub fn on_message(&mut self, socket: SocketId, text: &str) {
        if !self.is_current(socket) {
            return;
        }
        self.last_received_at = self.now();
        self.pong_deadline = None;
        if self.probing {
            self.probing = false;
            self.flush();
        }
        let message = match ServerMsg::parse(text) {
            Ok(message) => message,
            Err(error) => {
                log::warn!("[link] trame illisible ({error}) : {text}");
                return;
            }
        };
        match &message {
            ServerMsg::Pong => return,
            // Poste d'avant le heartbeat : il ne connaît pas `ping`, mais répond — ça suffit.
            ServerMsg::Error(error)
                if error.code == error_code::UNKNOWN_MESSAGE
                    && error.message.split(|character: char| !character.is_alphanumeric()).any(|word| word == "ping") =>
            {
                return;
            }
            ServerMsg::Unknown => log::debug!("[link] message ZRA inconnu : {text}"),
            _ => {}
        }
        self.events.push(LinkEvent::Message(message));
    }

    pub fn on_error(&mut self, socket: SocketId) {
        if self.is_current(socket) {
            self.last_error = Some(self.diagnosis.clone().unwrap_or_else(|| tr!("Connexion impossible.")));
        }
    }

    pub fn on_close(&mut self, socket: SocketId) {
        if self.is_current(socket) {
            self.lost(None);
        }
    }

    /// Connexion perdue, ou tenue pour morte. Sur mobile, une socket peut
    /// rester ouverte alors que plus rien ne passe : on l'abandonne tout de suite.
    fn lost(&mut self, reason: Option<String>) {
        let Some(socket) = self.socket.take() else { return };
        self.connect_deadline = None;
        self.heartbeat_at = None;
        self.pong_deadline = None;
        self.probing = false;
        self.ops.push(SocketOp::Close { socket: socket.id });
        if self.closed_by_us {
            self.set_status(Status::Idle);
            return;
        }
        self.fail_streak += 1;
        log::debug!("[link] {} : connexion perdue ({})", self.id, reason.as_deref().unwrap_or("fermée"));
        if let Some(reason) = reason {
            self.last_error = Some(self.diagnosis.clone().unwrap_or(reason));
        }
        self.set_status(Status::Offline);
        self.schedule_retry();
    }

    /// Prochaine échéance (ms epoch) à laquelle appeler `tick`.
    pub fn next_deadline(&self) -> Option<u64> {
        [self.connect_deadline, self.pong_deadline, self.heartbeat_at, self.retry_at].into_iter().flatten().min()
    }

    pub fn tick(&mut self) {
        let now = self.now();
        let due = |deadline: Option<u64>| deadline.is_some_and(|deadline| deadline <= now);
        if due(self.connect_deadline) {
            self.lost(Some(tr!("Délai de connexion dépassé.")));
        }
        if due(self.pong_deadline) {
            self.lost(Some(tr!("Le poste ne répond plus.")));
        }
        if due(self.heartbeat_at) {
            self.heartbeat_at = Some(now + HEARTBEAT_MS);
            self.probe(PONG_TIMEOUT_MS);
        }
        if due(self.retry_at) {
            self.retry_at = None;
            self.connect();
        }
    }

    /// `ping` ; sans aucune trame en retour dans `timeout_ms`, la connexion est abandonnée.
    fn probe(&mut self, timeout_ms: u64) {
        let Some(socket) = self.open_socket() else { return };
        self.probing = true;
        self.pong_deadline = Some(self.now() + timeout_ms);
        self.ops.push(SocketOp::Send { socket, text: ClientMsg::Ping.to_json() });
    }

    fn flush(&mut self) {
        let now = self.now();
        for (message, queued_at) in std::mem::take(&mut self.pending) {
            if !message.is_read() && now.saturating_sub(queued_at) > WRITE_TTL_MS {
                self.events.push(LinkEvent::Dropped(message));
                continue;
            }
            self.send(message);
        }
    }

    /// File bornée : au plafond, le plus ancien part (une écriture est signalée).
    fn queue(&mut self, message: ClientMsg) {
        if self.pending.len() >= PENDING_MAX
            && let Some((oldest, _)) = self.pending.pop_front()
            && !oldest.is_read()
        {
            self.events.push(LinkEvent::Dropped(oldest));
        }
        let now = self.now();
        self.pending.push_back((message, now));
    }

    fn schedule_retry(&mut self) {
        // Backoff court doublé, puis plateau long.
        let delay = BACKOFF_MS.get(self.attempt).copied().unwrap_or(LONG_BACKOFF_MS);
        self.attempt += 1;
        let jitter = (self.platform.random() * BACKOFF_JITTER_MS) as u64;
        self.retry_at = Some(self.now() + delay + jitter);
        log::debug!("[link] {} : retry dans {delay} ms (tentative {})", self.id, self.attempt);
        if self.fail_streak >= DIAGNOSE_AFTER_FAILURES && (self.fail_streak - DIAGNOSE_AFTER_FAILURES).is_multiple_of(DIAGNOSE_EVERY_FAILURES) {
            self.ops.push(SocketOp::Diagnose { url: self.url.clone() });
        }
    }

    /// Le diagnostic remplace le « connexion impossible » aveugle jusqu'à la reconnexion.
    pub fn on_diagnosis(&mut self, result: Diagnosis) {
        let relay = self.relay;
        let message = match result {
            Diagnosis::Http(403) if relay => tr!("Adresse refusée par le relais — IP privée uniquement (réseau local ou tunnel)."),
            Diagnosis::Http(403) => tr!("Accès refusé (403) — origine ou IP non autorisée (proxy, allowedOrigins)."),
            Diagnosis::Http(502..=504) if relay => tr!("Le relais répond mais pas le poste — machine éteinte ou daemon arrêté ?"),
            Diagnosis::Http(502..=504) => tr!("Le proxy répond mais pas le poste — machine éteinte ou daemon arrêté ?"),
            Diagnosis::Http(code) if !(200..300).contains(&code) => tr!("Le serveur répond {0} — configuration à vérifier.", code),
            Diagnosis::Http(_) => tr!("Le poste répond, mais le WebSocket échoue — réessai en cours."),
            Diagnosis::Unreachable if relay => tr!("Relais injoignable — réseau ou VPN coupé ?"),
            Diagnosis::Unreachable => tr!("Poste injoignable — réseau ou VPN coupé ?"),
        };
        if self.status == Status::Online {
            return;
        }
        self.diagnosis = Some(message.clone());
        self.last_error = Some(message);
        if self.status == Status::Offline {
            self.events.push(LinkEvent::Status(Status::Offline));
        }
    }

    fn fail(&mut self, error: String) {
        self.last_error = Some(error);
        self.fail_streak += 1;
        self.set_status(Status::Offline);
        self.schedule_retry();
    }

    /// Retour au premier plan, réseau revenu, bouton « réessayer ». En ligne,
    /// on vérifie que la connexion vit encore ; sinon, reconnexion immédiate.
    /// `reset` : le contexte réseau est neuf, le backoff repart de zéro et un
    /// handshake hérité de l'arrière-plan est coupé.
    pub fn wake(&mut self, reset: bool) {
        log::debug!("[link] {} : wake (état={:?}, reset={reset})", self.id, self.status);
        match self.status {
            Status::Online => return self.probe(PROBE_TIMEOUT_MS),
            Status::Connecting if !reset => return,
            _ => {}
        }
        self.retry_at = None;
        if reset {
            self.attempt = 0;
        }
        if let Some(socket) = self.socket.take() {
            self.ops.push(SocketOp::Close { socket: socket.id });
        }
        self.connect();
    }

    /// Envoie, ou met en file (renvoie `false`) : les lectures sont rejouées à
    /// la reconnexion, les écritures périment.
    pub fn send(&mut self, message: ClientMsg) -> bool {
        // Connexion silencieuse depuis trop longtemps (onglet gelé) : on
        // s'assure qu'elle vit avant de lui confier un message.
        if !self.probing && self.now().saturating_sub(self.last_received_at) > STALE_MS {
            self.probe(PROBE_TIMEOUT_MS);
        }
        let Some(socket) = self.open_socket().filter(|_| !self.probing) else {
            self.queue(message);
            return false;
        };
        match &message {
            ClientMsg::Subscribe { thread_id, .. } => {
                self.subscriptions.insert(thread_id.clone());
            }
            ClientMsg::Unsubscribe { thread_id } => {
                self.subscriptions.remove(thread_id);
            }
            _ => {}
        }
        self.ops.push(SocketOp::Send { socket, text: message.to_json() });
        true
    }

    /// L'abonnement est déjà parti sur cette connexion.
    pub fn subscribed_here(&self, thread_id: &str) -> bool {
        self.subscriptions.contains(thread_id)
    }

    /// Oublie les abonnements de la connexion (ignorés avant l'appairage).
    pub fn clear_subscriptions(&mut self) {
        self.subscriptions.clear();
    }

    pub fn close(&mut self) {
        self.closed_by_us = true;
        self.retry_at = None;
        self.connect_deadline = None;
        self.heartbeat_at = None;
        self.pong_deadline = None;
        if let Some(socket) = self.socket.take() {
            self.ops.push(SocketOp::Close { socket: socket.id });
        }
        self.set_status(Status::Idle);
    }

    fn set_status(&mut self, status: Status) {
        if self.status != status {
            self.status = status;
            self.events.push(LinkEvent::Status(status));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakePlatform;

    fn link() -> (Link, Rc<FakePlatform>) {
        let platform = Rc::new(FakePlatform::default());
        platform.now.set(1_000_000);
        (Link::new("m", "http://poste:7777", "zra-1", platform.clone()), platform)
    }

    fn opened(l: &mut Link) -> SocketId {
        l.connect();
        let Some(SocketOp::Open { socket, url }) = l.ops.pop() else { panic!() };
        assert_eq!(url, "ws://poste:7777/ws");
        l.on_open(socket);
        socket
    }

    fn sent(l: &mut Link) -> Vec<String> {
        l.ops.drain(..).filter_map(|op| if let SocketOp::Send { text, .. } = op { Some(text) } else { None }).collect()
    }

    #[test]
    fn adresse_websocket() {
        assert_eq!(ws_url("https://zra.example/to/10.0.0.2/").as_deref(), Some("wss://zra.example/to/10.0.0.2/ws"));
        assert_eq!(ws_url("http://h:7777?x#y").as_deref(), Some("ws://h:7777/ws"));
    }

    #[test]
    fn hello_puis_file_rejouee() {
        let (mut l, _) = link();
        assert!(!l.send(ClientMsg::ListThreads));
        let mut l2 = l;
        opened(&mut l2);
        let out = sent(&mut l2);
        assert_eq!(out, [r#"{"type":"hello","clientId":"zra-1"}"#, r#"{"type":"list_threads"}"#]);
        assert_eq!(l2.status, Status::Online);
    }

    #[test]
    fn ecriture_perimee_abandonnee() {
        let (mut l, p) = link();
        l.send(ClientMsg::Interrupt { thread_id: "t".into() });
        l.send(ClientMsg::LoadHistory { thread_id: "t".into() });
        p.advance(WRITE_TTL_MS + 1);
        opened(&mut l);
        assert!(l.events.iter().any(|e| matches!(e, LinkEvent::Dropped(ClientMsg::Interrupt { .. }))));
        assert_eq!(sent(&mut l).len(), 2, "hello + load_history");
    }

    #[test]
    fn backoff_puis_plateau() {
        let (mut l, p) = link();
        let mut delays = Vec::new();
        for _ in 0..8 {
            l.connect();
            let Some(SocketOp::Open { socket, .. }) = l.ops.pop() else { panic!() };
            l.on_close(socket);
            delays.push(l.next_deadline().unwrap() - p.now_ms());
            p.advance(*delays.last().unwrap());
            l.tick();
            l.ops.clear();
            // `tick` a relancé : on ferme la socket ouverte pour le tour suivant.
            l.socket = None;
        }
        assert_eq!(delays, [1000, 2000, 4000, 8000, 16000, 30000, 60000, 60000]);
        assert_eq!(l.status, Status::Connecting);
    }

    #[test]
    fn diagnostic_apres_trois_echecs() {
        let (mut l, _) = link();
        for _ in 0..3 {
            l.connect();
            let Some(SocketOp::Open { socket, .. }) = l.ops.pop() else { panic!() };
            l.on_close(socket);
        }
        assert!(l.ops.iter().any(|op| matches!(op, SocketOp::Diagnose { .. })));
        l.on_diagnosis(Diagnosis::Http(502));
        assert!(l.last_error.as_deref().unwrap().contains("proxy"));
    }

    #[test]
    fn heartbeat_et_pong_manquant() {
        let (mut l, p) = link();
        opened(&mut l);
        sent(&mut l);
        p.advance(HEARTBEAT_MS);
        l.tick();
        assert_eq!(sent(&mut l), [r#"{"type":"ping"}"#]);
        // Pendant la sonde, les envois attendent.
        assert!(!l.send(ClientMsg::ListThreads));
        p.advance(PONG_TIMEOUT_MS);
        l.tick();
        assert_eq!(l.status, Status::Offline);
        assert_eq!(l.last_error.as_deref(), Some("Le poste ne répond plus."));
    }

    #[test]
    fn reponse_a_la_sonde_libere_la_file() {
        let (mut l, p) = link();
        let socket = opened(&mut l);
        sent(&mut l);
        p.advance(STALE_MS + 1);
        assert!(!l.send(ClientMsg::ListThreads));
        assert_eq!(sent(&mut l), [r#"{"type":"ping"}"#]);
        l.on_message(socket, r#"{"type":"pong"}"#);
        assert_eq!(sent(&mut l), [r#"{"type":"list_threads"}"#]);
        assert!(l.events.iter().all(|e| !matches!(e, LinkEvent::Message(_))));
    }

    #[test]
    fn socket_perimee_ignoree() {
        let (mut l, _) = link();
        let old = opened(&mut l);
        l.wake(true);
        assert_eq!(l.status, Status::Online, "en ligne : wake sonde seulement");
        l.on_close(old);
        assert_eq!(l.status, Status::Offline);
        l.wake(true);
        l.on_message(old, r#"{"type":"threads","threads":[]}"#);
        assert!(l.events.iter().all(|e| !matches!(e, LinkEvent::Message(_))));
    }
}
