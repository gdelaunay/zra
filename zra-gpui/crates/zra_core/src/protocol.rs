//! Messages du WebSocket `/ws` (`docs/fr/protocol.md` §3 et §4).
//!
//! Côté daemon → client, seuls les champs dont le client se sert sont typés,
//! tous tolérants (absents = défaut). L'`update` d'un `acp_event` reste du JSON
//! brut : c'est la timeline qui le lit, sans jamais le réécrire.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

// ---- client → daemon ----

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ClientMsg {
    Hello {
        client_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        token: Option<String>,
    },
    Pair {
        code: String,
        label: String,
    },
    Ping,
    ListThreads,
    Subscribe {
        thread_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        since: Option<u64>,
    },
    Unsubscribe {
        thread_id: String,
    },
    LoadHistory {
        thread_id: String,
    },
    Send {
        thread_id: String,
        text: String,
        mode: SendMode,
    },
    Files {
        thread_id: String,
    },
    Interrupt {
        thread_id: String,
    },
    CancelQueued {
        thread_id: String,
        queue_id: String,
    },
    SetOption {
        thread_id: String,
        key: String,
        value: Value,
    },
    RespondPermission {
        thread_id: String,
        request_id: String,
        option_id: String,
    },
    RespondElicitation {
        thread_id: String,
        request_id: String,
        action: ElicitationAction,
        #[serde(skip_serializing_if = "Option::is_none")]
        content: Option<Value>,
    },
    NewThread {
        agent_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        folder_paths: Option<Vec<String>>,
    },
    NewProject {
        name: String,
        parent: String,
    },
    RenameThread {
        thread_id: String,
        title: String,
    },
    DeleteThread {
        thread_id: String,
    },
    PushSubscribe {
        machine_id: String,
        subscription: Value,
    },
    PushUnsubscribe {
        endpoint: String,
    },
    SetKeepAwake {
        mode: KeepAwakeMode,
    },
    /// Déclencheur de scénario, daemon bouchon uniquement.
    #[serde(rename = "zra/trigger")]
    Trigger {
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        thread_id: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendMode {
    #[default]
    Queue,
    Interrupt,
}

/// Réponse à une question de l'agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElicitationAction {
    Accept,
    Decline,
    Cancel,
}

/// Qui a tranché une permission ou une question.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolvedBy {
    Mobile,
    Desktop,
    /// Question retirée par l'agent (tour annulé, agent arrêté).
    Agent,
}

/// Garde éveillé ; un mode inconnu (poste plus récent) se lit comme `Off`, avec un log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String")]
pub enum KeepAwakeMode {
    #[serde(rename = "1h")]
    OneHour,
    #[serde(rename = "4h")]
    FourHours,
    #[serde(rename = "12h")]
    TwelveHours,
    #[serde(rename = "on")]
    On,
    #[default]
    #[serde(rename = "off")]
    Off,
}

impl From<String> for KeepAwakeMode {
    fn from(mode: String) -> Self {
        match mode.as_str() {
            "1h" => Self::OneHour,
            "4h" => Self::FourHours,
            "12h" => Self::TwelveHours,
            "on" => Self::On,
            "off" => Self::Off,
            _ => {
                log::warn!("garde éveillé : mode inconnu « {mode} », lu comme off");
                Self::Off
            }
        }
    }
}

/// `set_option.key` des sélecteurs de base ; sinon l'`id` d'une option de l'agent.
pub mod option_key {
    pub const MODE: &str = "mode";
    pub const MODEL: &str = "model";
}

/// Codes d'`error` que le client traite à part.
pub mod error_code {
    pub const UNKNOWN_MESSAGE: &str = "unknown_message";
    pub const NEW_THREAD_FAILED: &str = "new_thread_failed";
    pub const ELICITATION_EXPIRED: &str = "elicitation_expired";
}

impl ClientMsg {
    /// Lectures : rejouées à la reconnexion. Le reste (écritures) périme.
    pub fn is_read(&self) -> bool {
        matches!(
            self,
            Self::Subscribe { .. } | Self::Unsubscribe { .. } | Self::LoadHistory { .. } | Self::ListThreads | Self::Pair { .. }
        )
    }

    /// Ne peut échouer : clés de map en chaînes, aucun `Serialize` maison.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|error| {
            log::error!("[protocol] sérialisation impossible ({error}) : {self:?}");
            String::new()
        })
    }
}

// ---- daemon → client ----

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ServerMsg {
    AuthRequired {
        #[serde(default)]
        name: Option<String>,
    },
    Paired {
        token: String,
    },
    Machine(MachineInfo),
    Threads {
        #[serde(default)]
        threads: Vec<ThreadSummary>,
        #[serde(default)]
        projects: Option<Vec<ZedProject>>,
    },
    Files {
        thread_id: String,
        #[serde(default)]
        entries: Vec<FileEntry>,
        #[serde(default)]
        truncated: bool,
    },
    ThreadState(ThreadStateMsg),
    AcpEvent {
        thread_id: String,
        #[serde(default)]
        update: Value,
        #[serde(default)]
        at: Option<String>,
        #[serde(default)]
        seq: Option<u64>,
    },
    History {
        thread_id: String,
        #[serde(default)]
        updates: Vec<Value>,
        #[serde(default)]
        complete: Option<bool>,
        #[serde(default)]
        until: Option<u64>,
    },
    ThreadCreated {
        thread_id: String,
        #[serde(default)]
        agent_id: Option<String>,
    },
    ProjectCreated {
        #[serde(default)]
        folder_paths: Vec<String>,
    },
    PermissionResolved {
        thread_id: String,
        request_id: String,
        #[serde(default)]
        option_id: Option<String>,
        #[serde(default)]
        option_name: Option<String>,
        #[serde(default)]
        by: Option<ResolvedBy>,
    },
    ElicitationResolved {
        thread_id: String,
        request_id: String,
        #[serde(default)]
        action: Option<ElicitationAction>,
        #[serde(default)]
        by: Option<ResolvedBy>,
    },
    PushSubscribed,
    PushUnsubscribed,
    KeepAwake(KeepAwake),
    Error(ErrorMsg),
    Pong,
    /// Type inconnu : ignoré et tracé, jamais fatal (§2).
    #[serde(other)]
    Unknown,
}

impl ServerMsg {
    pub fn parse(text: &str) -> serde_json::Result<Self> {
        serde_json::from_str(text)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MachineInfo {
    pub name: Option<String>,
    pub os: Option<String>,
    pub zed_running: Option<bool>,
    pub version: Option<String>,
    pub agents: Option<Vec<AgentInfo>>,
    pub agent_icons: Option<HashMap<String, String>>,
    pub urls: Option<Vec<String>>,
    pub push_key: Option<String>,
    pub home: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: String,
    pub name: Option<String>,
    /// Entrée ZRA qui enveloppe cet agent par le shim.
    pub wraps: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadLife {
    Live,
    #[default]
    Closed,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Turn {
    #[default]
    Idle,
    Busy,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ThreadSummary {
    pub thread_id: String,
    pub session_id: Option<String>,
    pub agent_id: Option<String>,
    pub title: String,
    pub title_overridden: bool,
    pub folder_paths: Vec<String>,
    pub main_paths: Option<Vec<String>>,
    pub updated_at: Option<String>,
    pub interacted_at: Option<String>,
    pub archived: bool,
    pub remote: bool,
    pub turn: Option<Turn>,
    pub waiting: bool,
    pub state: ThreadLife,
    pub project_open: Option<bool>,
    pub can_rename: Option<bool>,
    pub can_delete: Option<bool>,
}

impl ThreadSummary {
    /// Montré dans la liste, comme le sidebar de Zed : ni brouillon, ni thread
    /// de l'agent natif, ni projet distant, ni thread sans dossier.
    pub fn listed(&self) -> bool {
        self.session_id.is_some() && self.agent_id.is_some() && !self.remote && !self.folder_paths.is_empty()
    }

    pub fn busy(&self) -> bool {
        self.turn == Some(Turn::Busy)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ZedProject {
    pub folder_paths: Vec<String>,
    pub open: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct FileEntry {
    pub path: String,
    pub label: String,
    pub name: String,
    pub dir: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QueuedMessage {
    pub queue_id: String,
    pub text: String,
    pub at: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub id: String,
    pub name: Option<String>,
}

/// Sélecteur de l'agent hors mode et modèle (`configOptions` ACP).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SessionOption {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub category: Option<String>,
    #[serde(rename = "type")]
    pub kind: SessionOptionKind,
    pub values: Vec<Choice>,
    pub current_value: Value,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
pub enum SessionOptionKind {
    Select,
    Boolean,
    /// Le shim écarte les types inconnus ; par tolérance, la vue les ignore aussi.
    #[default]
    Unknown,
}

impl From<String> for SessionOptionKind {
    fn from(kind: String) -> Self {
        match kind.as_str() {
            "select" => Self::Select,
            "boolean" => Self::Boolean,
            _ => {
                log::warn!("option de session : type inconnu « {kind} », ignorée");
                Self::Unknown
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct CommandInput {
    pub hint: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct AgentCommand {
    pub name: String,
    pub description: Option<String>,
    pub input: Option<CommandInput>,
}

/// `thread_state` : champ absent = inchangé.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ThreadStateMsg {
    pub thread_id: String,
    pub state: Option<ThreadLife>,
    pub turn: Option<Turn>,
    pub turn_since: Option<u64>,
    pub queue: Option<Vec<QueuedMessage>>,
    pub modes: Option<Vec<Choice>>,
    pub models: Option<Vec<Choice>>,
    pub options: Option<Vec<SessionOption>>,
    pub commands: Option<Vec<AgentCommand>>,
    pub current_mode_id: Option<String>,
    pub current_model_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct KeepAwake {
    pub mode: KeepAwakeMode,
    pub until: Option<u64>,
    pub active: bool,
    pub reason: Option<String>,
    pub supported: bool,
}

impl Default for KeepAwake {
    fn default() -> Self {
        Self { mode: KeepAwakeMode::Off, until: None, active: false, reason: None, supported: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ErrorMsg {
    pub code: String,
    pub message: String,
    pub thread_id: Option<String>,
    /// Détail ACP d'un refus de l'agent (`{ code, data }`).
    pub details: Option<Value>,
    /// Prompt refusé, rendu au brouillon.
    pub prompt: Option<Value>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn messages_client_au_format_du_protocole() {
        let hello = ClientMsg::Hello { client_id: "zra-1".into(), token: None };
        assert_eq!(hello.to_json(), r#"{"type":"hello","clientId":"zra-1"}"#);
        let send = ClientMsg::Send { thread_id: "ab".into(), text: "salut".into(), mode: SendMode::Interrupt };
        assert_eq!(
            serde_json::to_value(&send).unwrap(),
            json!({ "type": "send", "threadId": "ab", "text": "salut", "mode": "interrupt" })
        );
        let trigger = ClientMsg::Trigger { name: "full".into(), thread_id: None };
        assert_eq!(trigger.to_json(), r#"{"type":"zra/trigger","name":"full"}"#);
        assert!(ClientMsg::ListThreads.is_read());
        assert!(!send.is_read());
    }

    #[test]
    fn messages_daemon_tolerants() {
        let msg = ServerMsg::parse(r#"{"type":"threads","threads":[{"threadId":"a1","sessionId":"s","agentId":"claude-acp","folderPaths":["C:/x"],"state":"live","turn":"busy","extra":1}]}"#).unwrap();
        let ServerMsg::Threads { threads, projects } = msg else { panic!() };
        assert!(threads[0].listed() && threads[0].busy());
        assert_eq!(threads[0].state, ThreadLife::Live);
        assert!(projects.is_none());

        assert!(matches!(ServerMsg::parse(r#"{"type":"nouveau","x":1}"#).unwrap(), ServerMsg::Unknown));
        assert!(matches!(ServerMsg::parse(r#"{"type":"pong"}"#).unwrap(), ServerMsg::Pong));
        let ServerMsg::Error(err) = ServerMsg::parse(r#"{"type":"error","code":"x","message":"m"}"#).unwrap() else { panic!() };
        assert_eq!(err.code, "x");
        let ServerMsg::ThreadState(st) = ServerMsg::parse(r#"{"type":"thread_state","threadId":"t","turn":"busy","options":[{"id":"effort","name":"Effort","type":"select","values":[{"id":"high"}],"currentValue":"high"}]}"#).unwrap() else { panic!() };
        assert_eq!(st.turn, Some(Turn::Busy));
        assert!(st.queue.is_none());
        assert_eq!(st.options.unwrap()[0].current_value, json!("high"));
    }
}
