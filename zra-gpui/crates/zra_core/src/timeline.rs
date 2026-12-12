//! Réduction du flux ACP en une timeline affichable (port de `acp.js`).
//!
//! Principe de ZRA : on ne réinterprète rien. Un `sessionUpdate` inconnu
//! devient une entrée `Raw` repliée — jamais une erreur, jamais une perte.
//! Les contenus (blocs, contenus d'outil, schémas) restent en JSON brut : la
//! vue les lit, la timeline ne fait que les ranger.

use std::collections::HashMap;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::protocol::{ElicitationAction, ResolvedBy};
use crate::tr;

/// Devise d'un coût annoncé sans devise.
const DEFAULT_CURRENCY: &str = "USD";

/// Identifiant d'entrée, croissant dans l'ordre d'ajout : les entrées restent
/// triées par id, ce qui permet de les retrouver par dichotomie.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryId(pub u64);

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: EntryId,
    /// Incrémenté à chaque modification : la vue repeint ce qui a bougé.
    pub rev: u32,
    /// Date ISO de l'événement ; absente au rejeu d'historique.
    pub at: Option<String>,
    pub kind: EntryKind,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    User,
    #[default]
    Agent,
    Thought,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EntryKind {
    Message(Message),
    Tool(ToolCall),
    Plan(Plan),
    Permission(Permission),
    Elicitation(Elicitation),
    Compaction(Compaction),
    Notice(Notice),
    Raw(Raw),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Message {
    pub role: Role,
    /// ContentBlocks ACP ; les `text` consécutifs sont fusionnés.
    pub blocks: Vec<Value>,
    pub message_id: Option<String>,
    /// Plus rien ne s'y ajoute : le prochain chunk ouvre une nouvelle bulle.
    pub closed: bool,
    /// Écho local d'un message envoyé depuis le mobile.
    pub local: bool,
    pub pending: bool,
    pub failed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Read,
    Edit,
    Delete,
    Move,
    Search,
    Execute,
    Think,
    Fetch,
    SwitchMode,
    Other,
}

impl ToolKind {
    fn parse(v: &Value) -> Option<Self> {
        Some(match v.as_str()? {
            "read" => Self::Read,
            "edit" => Self::Edit,
            "delete" => Self::Delete,
            "move" => Self::Move,
            "search" => Self::Search,
            "execute" => Self::Execute,
            "think" => Self::Think,
            "fetch" => Self::Fetch,
            "switch_mode" => Self::SwitchMode,
            "other" => Self::Other,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
}

impl ToolStatus {
    fn parse(v: &Value) -> Option<Self> {
        Some(match v.as_str()? {
            "pending" => Self::Pending,
            "in_progress" => Self::InProgress,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
    pub tool_call_id: String,
    pub title: String,
    pub kind: ToolKind,
    pub status: ToolStatus,
    /// `ToolCallContent` : `content`, `diff`, `terminal`.
    pub content: Vec<Value>,
    pub locations: Vec<Value>,
    pub raw_input: Option<Value>,
    pub raw_output: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub items: Vec<Value>,
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Permission {
    pub request_id: String,
    pub tool_call: Value,
    pub tool_call_id: Option<String>,
    pub options: Vec<Value>,
    pub resolved: bool,
    /// Réponse partie, pas encore confirmée par le daemon.
    pub pending_option_id: Option<String>,
    pub outcome: Option<String>,
    pub by: Option<ResolvedBy>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElicitationMode {
    Form,
    Url,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Elicitation {
    pub request_id: String,
    pub tool_call_id: Option<String>,
    pub mode: ElicitationMode,
    pub url: Option<String>,
    pub message: String,
    pub schema: Value,
    /// Réponses saisies : elles survivent aux re-rendus.
    pub values: Map<String, Value>,
    pub resolved: bool,
    pub pending_action: Option<ElicitationAction>,
    pub action: Option<ElicitationAction>,
    pub by: Option<ResolvedBy>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Compaction {
    pub compaction_id: Value,
    pub status: String,
    pub blocks: Vec<Value>,
    pub error: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeLevel {
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    pub level: NoticeLevel,
    /// S'efface au prochain envoi (« Tour interrompu »).
    pub until_send: bool,
    pub dismissed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Raw {
    pub kind: String,
    pub payload: Value,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExitStatus {
    pub exit_code: Option<i64>,
    pub signal: Option<String>,
}

/// Terminal tenu par l'agent, rattaché aux tool calls qui l'embarquent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Terminal {
    pub output: String,
    pub exit_status: Option<ExitStatus>,
    pub truncated: bool,
    pub cwd: Option<String>,
    pub started_at: Option<String>,
    pub ended_at: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    pub used: f64,
    pub size: Option<f64>,
    pub cost: Option<Cost>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cost {
    pub amount: f64,
    pub currency: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionInfo {
    pub title: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetaChange {
    Usage,
    Info,
}

/// Ce qu'un événement a changé, pour la vue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Add(EntryId),
    Update(EntryId),
    Meta(MetaChange),
}

/// Contexte d'un événement : sa date, et maintenant (repli des durées).
#[derive(Clone, Debug, Default)]
pub struct EventMeta {
    pub at: Option<String>,
    pub now: String,
}

#[derive(Debug, Default)]
pub struct Timeline {
    pub entries: Vec<Entry>,
    next_id: u64,
    by_tool_call: HashMap<String, EntryId>,
    pub terminals: HashMap<String, Terminal>,
    plan_entry: Option<EntryId>,
    pub available_commands: Vec<Value>,
    pub current_mode_id: Option<String>,
    pub usage: Option<Usage>,
    pub info: SessionInfo,
}

fn str_of(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_string)
}

/// Valeur d'énumération ; absente ou inconnue : `None`.
fn enum_of<T: DeserializeOwned>(value: &Value, key: &str) -> Option<T> {
    serde_json::from_value(value.get(key)?.clone()).ok()
}

/// Champ présent (même `null`) : c'est la règle « absent = inchangé » de l'ACP.
fn has(value: &Value, key: &str) -> bool {
    value.get(key).is_some()
}

fn array_of(value: &Value, key: &str) -> Vec<Value> {
    value.get(key).and_then(Value::as_array).cloned().unwrap_or_default()
}

/// Identifiant ACP sous forme de chaîne (les agents envoient parfois un nombre).
fn id_of(value: &Value, key: &str) -> Option<String> {
    match value.get(key)? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

impl Timeline {
    pub fn new() -> Self {
        Self::default()
    }

    /// Applique un `session/update` ACP (payload verbatim du daemon).
    pub fn apply(&mut self, update: &Value, meta: &EventMeta) -> Vec<Change> {
        if !update.is_object() {
            return Vec::new();
        }
        let kind = update.get("sessionUpdate").or_else(|| update.get("type")).and_then(Value::as_str).unwrap_or("");
        let message_id = str_of(update, "messageId");
        let content = update.get("content");

        match kind {
            "user_message_chunk" => vec![self.chunk(Role::User, content, meta, message_id)],
            "agent_message_chunk" => vec![self.chunk(Role::Agent, content, meta, message_id)],
            "agent_thought_chunk" => vec![self.chunk(Role::Thought, content, meta, message_id)],

            "tool_call" => {
                let mut changes = vec![self.tool_call(update, meta)];
                changes.extend(self.terminal_meta(update, meta));
                changes
            }
            "tool_call_update" => {
                let mut changes = vec![self.tool_call_update(update, meta)];
                changes.extend(self.terminal_meta(update, meta));
                changes
            }

            "plan" => vec![self.plan(update, meta)],

            // Avis de l'agent (`push_notice`) : une ligne dans le fil.
            "notice" => {
                self.close_open_message();
                let text = [str_of(update, "title"), str_of(update, "description")]
                    .into_iter()
                    .flatten()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" — ");
                let level = match update.get("severity").and_then(Value::as_str) {
                    Some("warning" | "error") => NoticeLevel::Warn,
                    _ => NoticeLevel::Info,
                };
                let text = if text.is_empty() { tr!("Avis de l'agent") } else { text };
                vec![self.push(meta.at.clone(), EntryKind::Notice(Notice { text, level, until_send: false, dismissed: false }))]
            }
            "compaction_update" => {
                let id = update.get("compactionId").cloned().unwrap_or(Value::Null);
                vec![self.compaction(id, meta, |c| {
                    if let Some(status) = update.get("status").and_then(Value::as_str) {
                        c.status = status.to_string();
                    }
                    if let Some(summary) = update.get("summary").and_then(Value::as_array) {
                        c.blocks = summary.clone();
                    }
                    if let Some(error) = update.get("error") {
                        c.error = (!error.is_null() && error != &Value::Bool(false) && error != "").then(|| error.clone());
                    }
                })]
            }
            "compaction_summary_chunk" => {
                let id = update.get("compactionId").cloned().unwrap_or(Value::Null);
                vec![self.compaction(id, meta, |c| {
                    if let Some(block) = content.filter(|b| !b.is_null()) {
                        c.blocks.push(block.clone());
                    }
                })]
            }

            "available_commands_update" => {
                self.available_commands = update
                    .get("availableCommands")
                    .or_else(|| update.get("commands"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                Vec::new()
            }
            // État de la session, pas un message : il se lit dans la command bar.
            "current_mode_update" => {
                self.current_mode_id = str_of(update, "currentModeId").or_else(|| str_of(update, "modeId"));
                Vec::new()
            }
            // Les options arrivent déjà par `thread_state` : silence plutôt
            // qu'un bloc brut à chaque changement de mode.
            "config_option_update" => Vec::new(),
            "usage_update" => self.usage_update(update),
            "session_info_update" => self.session_info_update(update),

            // Extensions ZRA : le daemon ajoute ses événements sous un préfixe.
            "zra/terminal_output" => {
                let Some(id) = str_of(update, "terminalId") else { return Vec::new() };
                self.terminal_output(&id, TerminalPatch::from_extension(update), meta)
            }
            "zra/notice" => {
                let level = match update.get("level").and_then(Value::as_str) {
                    Some("warn") => NoticeLevel::Warn,
                    Some("error") => NoticeLevel::Error,
                    _ => NoticeLevel::Info,
                };
                let notice = Notice {
                    text: str_of(update, "text").unwrap_or_default(),
                    level,
                    until_send: update.get("untilSend").and_then(Value::as_bool).unwrap_or(false),
                    dismissed: false,
                };
                vec![self.push(meta.at.clone(), EntryKind::Notice(notice))]
            }
            "zra/elicitation" => self.elicitation(update, meta),
            "zra/elicitation_resolved" => {
                let Some(id) = id_of(update, "requestId") else { return Vec::new() };
                self.resolve_elicitation(&id, enum_of(update, "action"), enum_of(update, "by"), false)
            }
            "zra/permission_resolved" => {
                let Some(id) = id_of(update, "requestId") else { return Vec::new() };
                let by = enum_of(update, "by").unwrap_or(ResolvedBy::Desktop);
                self.resolve_permission(&id, str_of(update, "optionId"), str_of(update, "optionName"), Some(by), false)
            }

            _ => {
                // Demande de permission : arrive comme requête ACP, pas comme notification.
                if update.get("options").is_some_and(|options| !options.is_null())
                    && update.get("toolCall").is_some_and(|tool_call| !tool_call.is_null())
                {
                    return self.permission(update, meta);
                }
                let kind = if kind.is_empty() { "?" } else { kind };
                vec![self.push(meta.at.clone(), EntryKind::Raw(Raw { kind: kind.to_string(), payload: update.clone() }))]
            }
        }
    }

    // ---- accès ----

    pub fn index_of(&self, id: EntryId) -> Option<usize> {
        self.entries.binary_search_by_key(&id, |e| e.id).ok()
    }

    pub fn get(&self, id: EntryId) -> Option<&Entry> {
        self.index_of(id).map(|i| &self.entries[i])
    }

    pub fn get_mut(&mut self, id: EntryId) -> Option<&mut Entry> {
        self.index_of(id).map(|i| &mut self.entries[i])
    }

    /// Retire une entrée (écho local remplacé par le message réel).
    pub fn remove(&mut self, id: EntryId) -> bool {
        match self.index_of(id) {
            Some(i) => {
                self.entries.remove(i);
                true
            }
            None => false,
        }
    }

    /// Demandes encore ouvertes.
    pub fn pending_permissions(&self) -> impl Iterator<Item = (&Entry, &Permission)> {
        self.entries.iter().filter_map(|e| match &e.kind {
            EntryKind::Permission(p) if !p.resolved => Some((e, p)),
            _ => None,
        })
    }

    pub fn pending_elicitations(&self) -> impl Iterator<Item = (&Entry, &Elicitation)> {
        self.entries.iter().filter_map(|e| match &e.kind {
            EntryKind::Elicitation(q) if !q.resolved => Some((e, q)),
            _ => None,
        })
    }

    pub fn find_permission(&self, request_id: &str) -> Option<&Permission> {
        self.entries.iter().find_map(|e| match &e.kind {
            EntryKind::Permission(p) if p.request_id == request_id => Some(p),
            _ => None,
        })
    }

    pub fn find_elicitation(&self, request_id: &str) -> Option<&Elicitation> {
        self.entries.iter().find_map(|e| match &e.kind {
            EntryKind::Elicitation(q) if q.request_id == request_id => Some(q),
            _ => None,
        })
    }

    /// Demande la plus récente rattachée à un tool call.
    pub fn permission_for(&self, tool_call_id: &str) -> Option<&Permission> {
        self.entries.iter().rev().find_map(|e| match &e.kind {
            EntryKind::Permission(p) if p.tool_call_id.as_deref() == Some(tool_call_id) => Some(p),
            _ => None,
        })
    }

    // ---- écritures ----

    pub fn push(&mut self, at: Option<String>, kind: EntryKind) -> Change {
        Change::Add(self.push_entry(at, kind))
    }

    fn push_entry(&mut self, at: Option<String>, kind: EntryKind) -> EntryId {
        self.next_id += 1;
        let id = EntryId(self.next_id);
        self.entries.push(Entry { id, rev: 0, at, kind });
        id
    }

    /// Écho local d'un message envoyé : affiché tout de suite, en attente.
    pub fn push_local_user(&mut self, text: &str, at: Option<String>) -> EntryId {
        let message = Message {
            role: Role::User,
            blocks: vec![serde_json::json!({ "type": "text", "text": text })],
            local: true,
            pending: true,
            ..Default::default()
        };
        self.push_entry(at, EntryKind::Message(message))
    }

    /// Modifie une entrée et incrémente sa révision.
    pub fn touch(&mut self, id: EntryId, modify: impl FnOnce(&mut EntryKind)) -> Option<Change> {
        let entry = self.get_mut(id)?;
        modify(&mut entry.kind);
        entry.rev += 1;
        Some(Change::Update(id))
    }

    /// Verrouille une demande de permission : réponse partie (`pending`) puis
    /// tranchée. `by` dit qui a répondu — mobile ou poste.
    pub fn resolve_permission(
        &mut self,
        request_id: &str,
        option_id: Option<String>,
        option_name: Option<String>,
        by: Option<ResolvedBy>,
        pending: bool,
    ) -> Vec<Change> {
        let Some(id) = self.entries.iter().find_map(|e| match &e.kind {
            EntryKind::Permission(p) if p.request_id == request_id && !p.resolved => Some(e.id),
            _ => None,
        }) else {
            return Vec::new();
        };
        self.touch(id, |kind| {
            let EntryKind::Permission(p) = kind else { return };
            if option_id.is_some() {
                p.pending_option_id = option_id.clone();
            }
            if !pending {
                p.resolved = true;
                let chosen = option_id.as_deref().or(p.pending_option_id.as_deref());
                let name = chosen.and_then(|chosen_id| {
                    p.options
                        .iter()
                        .find(|option| option.get("optionId").and_then(Value::as_str) == Some(chosen_id))
                        .and_then(|option| str_of(option, "name"))
                });
                p.outcome = option_name.or(name).or_else(|| chosen.map(str::to_string));
                p.by = Some(by.unwrap_or(ResolvedBy::Mobile));
            }
        })
        .into_iter()
        .collect()
    }

    /// Question répondue : `pending` tant que le daemon n'a pas confirmé, puis
    /// close — elle quitte alors le fil, comme dans Zed.
    pub fn resolve_elicitation(
        &mut self,
        request_id: &str,
        action: Option<ElicitationAction>,
        by: Option<ResolvedBy>,
        pending: bool,
    ) -> Vec<Change> {
        let Some(id) = self.entries.iter().find_map(|e| match &e.kind {
            EntryKind::Elicitation(q) if q.request_id == request_id && !q.resolved => Some(e.id),
            _ => None,
        }) else {
            return Vec::new();
        };
        self.touch(id, |kind| {
            let EntryKind::Elicitation(q) = kind else { return };
            if action.is_some() {
                q.pending_action = action;
            }
            if !pending {
                q.resolved = true;
                q.action = Some(action.unwrap_or(ElicitationAction::Cancel));
                q.by = Some(by.unwrap_or(ResolvedBy::Mobile));
            }
        })
        .into_iter()
        .collect()
    }

    // ---- internes ----

    fn last_message_mut(&mut self) -> Option<&mut Message> {
        match &mut self.entries.last_mut()?.kind {
            EntryKind::Message(m) => Some(m),
            _ => None,
        }
    }

    fn chunk(&mut self, role: Role, content: Option<&Value>, meta: &EventMeta, message_id: Option<String>) -> Change {
        // Deux `messageId` connus et différents : deux messages (`can_merge_message_chunks`).
        if let (Some(last), Some(incoming_id)) = (self.last_message_mut(), &message_id)
            && last.message_id.as_ref().is_some_and(|last_id| last_id != incoming_id)
        {
            last.closed = true;
        }
        if let Some(entry) = self.entries.last_mut()
            && let EntryKind::Message(message) = &mut entry.kind
            && message.role == role
            && !message.closed
            && !message.local
            // Messages utilisateur : un par bulle, sauf blocs d'un même prompt
            // (même `at`, posé par le shim) ; `at` absent (historique) : regroupés.
            && (role != Role::User || meta.at.is_none() || entry.at == meta.at)
        {
            if message.message_id.is_none() {
                message.message_id = message_id;
            }
            append_blocks(&mut message.blocks, content);
            entry.rev += 1;
            return Change::Update(entry.id);
        }
        let mut message = Message { role, message_id, ..Default::default() };
        append_blocks(&mut message.blocks, content);
        self.push(meta.at.clone(), EntryKind::Message(message))
    }

    /// Coupe le regroupement de chunks : le prochain ouvre une nouvelle bulle.
    fn close_open_message(&mut self) {
        if let Some(m) = self.last_message_mut() {
            m.closed = true;
        }
    }

    /// `tool_call` d'un id connu : mise à jour, comme `upsert_tool_call`.
    fn tool_call(&mut self, update: &Value, meta: &EventMeta) -> Change {
        let id = id_of(update, "toolCallId").or_else(|| id_of(update, "id"));
        if id.as_ref().is_some_and(|id| self.by_tool_call.contains_key(id)) {
            return self.tool_call_update(update, meta);
        }
        let tool_call_id = id.unwrap_or_else(|| format!("e{}", self.next_id + 1));
        let title = str_of(update, "title")
            .filter(|title| !title.is_empty())
            .or_else(|| str_of(update, "name"))
            .unwrap_or_else(|| tr!("Outil"));
        let tool = ToolCall {
            tool_call_id: tool_call_id.clone(),
            title,
            kind: update.get("kind").and_then(ToolKind::parse).unwrap_or(ToolKind::Other),
            status: update.get("status").and_then(ToolStatus::parse).unwrap_or(ToolStatus::Pending),
            content: array_of(update, "content"),
            locations: array_of(update, "locations"),
            raw_input: update.get("rawInput").cloned(),
            raw_output: update.get("rawOutput").cloned(),
        };
        // Clôt le message en cours avant d'ajouter la carte.
        self.close_open_message();
        let entry = self.push_entry(meta.at.clone(), EntryKind::Tool(tool));
        self.by_tool_call.insert(tool_call_id, entry);
        Change::Add(entry)
    }

    fn tool_call_update(&mut self, update: &Value, meta: &EventMeta) -> Change {
        let id = id_of(update, "toolCallId").or_else(|| id_of(update, "id"));
        let known = id.as_ref().and_then(|id| self.by_tool_call.get(id)).copied();
        let touched = known.and_then(|entry| {
            self.touch(entry, |kind| {
                let EntryKind::Tool(tool) = kind else { return };
                if let Some(title) = update.get("title").and_then(Value::as_str) {
                    tool.title = title.to_string();
                }
                if let Some(tool_kind) = update.get("kind").and_then(ToolKind::parse) {
                    tool.kind = tool_kind;
                }
                if let Some(status) = update.get("status").and_then(ToolStatus::parse) {
                    tool.status = status;
                }
                if has(update, "content") {
                    tool.content = array_of(update, "content");
                }
                if has(update, "locations") {
                    tool.locations = array_of(update, "locations");
                }
                if let Some(raw_input) = update.get("rawInput") {
                    tool.raw_input = Some(raw_input.clone());
                }
                if let Some(raw_output) = update.get("rawOutput") {
                    tool.raw_output = Some(raw_output.clone());
                }
            })
        });
        if let Some(change) = touched {
            return change;
        }
        // Update orphelin : Zed matérialise un appel en échec.
        if let Some(id) = &id {
            self.by_tool_call.remove(id);
        }
        let orphan = serde_json::json!({
            "toolCallId": id, "title": tr!("Appel d'outil introuvable."), "status": "failed",
        });
        self.tool_call(&orphan, meta)
    }

    /// Compaction du contexte : une entrée par `compactionId`, mise à jour sur place.
    fn compaction(&mut self, compaction_id: Value, meta: &EventMeta, apply: impl FnOnce(&mut Compaction)) -> Change {
        let known = self.entries.iter_mut().find_map(|entry| match &mut entry.kind {
            EntryKind::Compaction(compaction) if compaction.compaction_id == compaction_id => Some((entry.id, &mut entry.rev, compaction)),
            _ => None,
        });
        if let Some((id, rev, compaction)) = known {
            apply(compaction);
            *rev += 1;
            return Change::Update(id);
        }
        self.close_open_message();
        let mut compaction = Compaction { compaction_id, status: "in_progress".into(), blocks: Vec::new(), error: None };
        apply(&mut compaction);
        self.push(meta.at.clone(), EntryKind::Compaction(compaction))
    }

    fn plan(&mut self, update: &Value, meta: &EventMeta) -> Change {
        let items = array_of(update, "entries");
        if let Some(change) = self.plan_entry.and_then(|id| {
            self.touch(id, |kind| {
                if let EntryKind::Plan(plan) = kind {
                    plan.items = items.clone()
                }
            })
        }) {
            return change;
        }
        let id = self.push_entry(meta.at.clone(), EntryKind::Plan(Plan { items, open: true }));
        self.plan_entry = Some(id);
        Change::Add(id)
    }

    /// Demande de permission. Comme Zed (`upsert_tool_call`), son tool call est
    /// créé ou mis à jour : la demande s'affiche dans sa carte.
    fn permission(&mut self, request: &Value, meta: &EventMeta) -> Vec<Change> {
        let mut changes = Vec::new();
        let tool_call = request.get("toolCall").cloned().unwrap_or(Value::Null);
        let tool_call_id = id_of(&tool_call, "toolCallId");
        if tool_call_id.is_some() {
            changes.push(self.tool_call(&tool_call, meta));
        }
        self.close_open_message();
        let request_id = id_of(request, "requestId")
            .or_else(|| id_of(request, "id"))
            .unwrap_or_else(|| format!("e{}", self.next_id + 1));
        changes.push(self.push(
            meta.at.clone(),
            EntryKind::Permission(Permission {
                request_id,
                tool_call,
                tool_call_id,
                options: array_of(request, "options"),
                resolved: false,
                pending_option_id: None,
                outcome: None,
                by: None,
            }),
        ));
        changes
    }

    /// Question de l'agent (élicitation en formulaire) : une entrée du fil,
    /// comme `AgentThreadEntry::Elicitation` de Zed.
    fn elicitation(&mut self, update: &Value, meta: &EventMeta) -> Vec<Change> {
        let Some(request_id) = id_of(update, "requestId") else { return Vec::new() };
        if self.find_elicitation(&request_id).is_some() {
            return Vec::new();
        }
        self.close_open_message();
        let schema = update
            .get("requestedSchema")
            .filter(|schema| schema.is_object())
            .cloned()
            .unwrap_or_else(|| serde_json::json!({ "type": "object", "properties": {} }));
        let mode = if update.get("mode").and_then(Value::as_str) == Some("url") { ElicitationMode::Url } else { ElicitationMode::Form };
        let elicitation = Elicitation {
            request_id,
            tool_call_id: id_of(update, "toolCallId"),
            mode,
            url: str_of(update, "url"),
            message: str_of(update, "message").unwrap_or_default(),
            schema,
            values: Map::new(),
            resolved: false,
            pending_action: None,
            action: None,
            by: None,
        };
        vec![self.push(meta.at.clone(), EntryKind::Elicitation(elicitation))]
    }

    /// `used`/`size` en tokens. Le coût n'arrive qu'en fin de tour, et pas chez
    /// tous les agents : un update sans `cost` garde le dernier connu.
    fn usage_update(&mut self, update: &Value) -> Vec<Change> {
        let Some(used) = number(update.get("used")) else { return Vec::new() };
        let size = number(update.get("size")).filter(|size| *size > 0.0);
        let cost = update
            .get("cost")
            .and_then(|cost| {
                Some(Cost {
                    amount: number(cost.get("amount"))?,
                    currency: str_of(cost, "currency").unwrap_or_else(|| DEFAULT_CURRENCY.into()),
                })
            })
            .or_else(|| self.usage.as_ref().and_then(|usage| usage.cost.clone()));
        self.usage = Some(Usage { used, size, cost });
        vec![Change::Meta(MetaChange::Usage)]
    }

    /// Champ absent = inchangé ; `title: null` = effacé (ACP).
    fn session_info_update(&mut self, update: &Value) -> Vec<Change> {
        if has(update, "title") {
            self.info.title = str_of(update, "title").filter(|title| !title.trim().is_empty());
        }
        if has(update, "updatedAt") {
            self.info.updated_at = str_of(update, "updatedAt");
        }
        vec![Change::Meta(MetaChange::Info)]
    }

    /// Terminal tenu par l'agent lui-même (`_meta.terminal_*` des tool calls,
    /// `handle_session_notification` de Zed) : création, sortie et fin.
    fn terminal_meta(&mut self, update: &Value, meta: &EventMeta) -> Vec<Change> {
        let Some(agent_meta) = update.get("_meta").filter(|agent_meta| agent_meta.is_object()) else { return Vec::new() };
        let mut changes = Vec::new();
        if let Some(info) = agent_meta.get("terminal_info")
            && let Some(id) = str_of(info, "terminal_id")
        {
            let terminal = self.terminals.entry(id.clone()).or_insert_with(|| Terminal {
                started_at: Some(meta.at.clone().unwrap_or_else(|| meta.now.clone())),
                ..Default::default()
            });
            if terminal.cwd.is_none()
                && let Some(cwd) = str_of(info, "cwd").filter(|cwd| !cwd.is_empty())
            {
                terminal.cwd = Some(cwd);
                changes.extend(self.touch_terminal(&id));
            }
        }
        if let Some(output) = agent_meta.get("terminal_output")
            && let (Some(id), Some(data)) = (str_of(output, "terminal_id"), str_of(output, "data"))
        {
            let patch = TerminalPatch { output: Some(data), append: true, ..Default::default() };
            changes.extend(self.terminal_output(&id, patch, meta));
        }
        if let Some(exit) = agent_meta.get("terminal_exit")
            && let Some(id) = str_of(exit, "terminal_id")
        {
            let patch = TerminalPatch {
                exit_status: Some(Some(ExitStatus { exit_code: exit.get("exit_code").and_then(Value::as_i64), signal: str_of(exit, "signal") })),
                ended_at: Some(meta.at.clone().unwrap_or_else(|| meta.now.clone())),
                ..Default::default()
            };
            changes.extend(self.terminal_output(&id, patch, meta));
        }
        changes
    }

    fn terminal_output(&mut self, id: &str, patch: TerminalPatch, meta: &EventMeta) -> Vec<Change> {
        let terminal = self.terminals.entry(id.to_string()).or_default();
        match (patch.output, patch.append) {
            (Some(output), true) => terminal.output.push_str(&output),
            (Some(output), false) => terminal.output = output,
            (None, _) => {}
        }
        if let Some(status) = patch.exit_status {
            terminal.exit_status = status;
        }
        if let Some(truncated) = patch.truncated {
            terminal.truncated = truncated;
        }
        // Fin : date de l'événement (juste au rejeu), sinon maintenant.
        if let Some(ended) = patch.ended_at {
            terminal.ended_at = Some(ended);
        } else if terminal.ended_at.is_none() && terminal.exit_status.is_some() {
            terminal.ended_at = Some(meta.at.clone().unwrap_or_else(|| meta.now.clone()));
        }
        self.touch_terminal(id)
    }

    /// Repeindre les tool calls qui embarquent ce terminal.
    fn touch_terminal(&mut self, terminal_id: &str) -> Vec<Change> {
        let ids: Vec<EntryId> = self
            .entries
            .iter()
            .filter(|entry| match &entry.kind {
                EntryKind::Tool(tool) => tool.content.iter().any(|content| {
                    content.get("type").and_then(Value::as_str) == Some("terminal")
                        && content.get("terminalId").and_then(Value::as_str) == Some(terminal_id)
                }),
                _ => false,
            })
            .map(|entry| entry.id)
            .collect();
        ids.into_iter().filter_map(|id| self.touch(id, |_| {})).collect()
    }
}

/// Changement d'un terminal ; `None` = inchangé.
#[derive(Default)]
struct TerminalPatch {
    output: Option<String>,
    append: bool,
    exit_status: Option<Option<ExitStatus>>,
    truncated: Option<bool>,
    ended_at: Option<String>,
}

impl TerminalPatch {
    /// `zra/terminal_output` : sortie complète (ou ajout), statut de sortie, troncature.
    fn from_extension(update: &Value) -> Self {
        let exit_status = update.get("exitStatus").map(|status| {
            status.is_object().then(|| ExitStatus {
                exit_code: status.get("exitCode").and_then(Value::as_i64),
                signal: str_of(status, "signal"),
            })
        });
        Self {
            output: str_of(update, "output"),
            append: update.get("append").and_then(Value::as_bool).unwrap_or(false),
            exit_status,
            truncated: update.get("truncated").and_then(Value::as_bool),
            ended_at: str_of(update, "endedAt"),
        }
    }
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
    .filter(|number: &f64| number.is_finite())
}

/// Ajoute un bloc (ou un tableau de blocs) ; deux `text` consécutifs fusionnent.
fn append_blocks(blocks: &mut Vec<Value>, content: Option<&Value>) {
    let incoming: Vec<&Value> = match content {
        None | Some(Value::Null) => return,
        Some(Value::Array(items)) => items.iter().collect(),
        Some(block) => vec![block],
    };
    for block in incoming {
        if block.is_null() {
            continue;
        }
        let is_text = block.get("type").and_then(Value::as_str) == Some("text");
        if is_text
            && let Some(Value::Object(last)) = blocks.last_mut()
            && last.get("type").and_then(Value::as_str) == Some("text")
        {
            let added = block.get("text").and_then(Value::as_str).unwrap_or("");
            match last.get_mut("text") {
                Some(Value::String(text)) => text.push_str(added),
                _ => {
                    last.insert("text".into(), added.into());
                }
            }
            continue;
        }
        blocks.push(block.clone());
    }
}

/// Texte plat d'un ContentBlock, pour les aperçus et la comparaison des échos.
pub fn block_text(block: &Value) -> String {
    match block.get("type").and_then(Value::as_str) {
        Some("text") => str_of(block, "text").unwrap_or_default(),
        Some("resource_link") => str_of(block, "name")
            .filter(|name| !name.is_empty())
            .or_else(|| str_of(block, "uri"))
            .unwrap_or_default(),
        Some("resource") => block
            .get("resource")
            .and_then(|resource| str_of(resource, "text").or_else(|| str_of(resource, "uri")))
            .unwrap_or_default(),
        Some("image") => "[image]".into(),
        Some("audio") => "[audio]".into(),
        _ => String::new(),
    }
}

pub fn blocks_text(blocks: &[Value]) -> String {
    blocks.iter().map(block_text).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(s: &str) -> EventMeta {
        EventMeta { at: Some(s.into()), now: "now".into() }
    }

    fn text_of(tl: &Timeline, i: usize) -> String {
        match &tl.entries[i].kind {
            EntryKind::Message(m) => blocks_text(&m.blocks),
            other => panic!("pas un message : {other:?}"),
        }
    }

    #[test]
    fn chunks_fusionnes_puis_coupes() {
        let mut tl = Timeline::new();
        let chunk = |t: &str| json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": t } });
        assert!(matches!(tl.apply(&chunk("Bon"), &at("1"))[..], [Change::Add(_)]));
        assert!(matches!(tl.apply(&chunk("jour"), &at("1"))[..], [Change::Update(_)]));
        assert_eq!(text_of(&tl, 0), "Bonjour");
        assert_eq!(tl.entries[0].rev, 1);

        // Un messageId différent ouvre un nouveau message.
        tl.apply(&json!({ "sessionUpdate": "agent_message_chunk", "messageId": "a", "content": { "type": "text", "text": "x" } }), &at("2"));
        tl.apply(&json!({ "sessionUpdate": "agent_message_chunk", "messageId": "b", "content": { "type": "text", "text": "y" } }), &at("2"));
        assert_eq!(tl.entries.len(), 2);
        assert_eq!(text_of(&tl, 0), "Bonjourx");
        assert_eq!(text_of(&tl, 1), "y");
    }

    #[test]
    fn messages_utilisateur_regroupes_par_prompt() {
        let mut tl = Timeline::new();
        let user = |t: &str| json!({ "sessionUpdate": "user_message_chunk", "content": { "type": "text", "text": t } });
        tl.apply(&user("a"), &at("1"));
        tl.apply(&user("b"), &at("1"));
        tl.apply(&user("c"), &at("2"));
        assert_eq!(tl.entries.len(), 2);
        // Historique (sans `at`) : regroupés.
        tl.apply(&user("d"), &EventMeta::default());
        assert_eq!(tl.entries.len(), 2);
        assert_eq!(text_of(&tl, 1), "cd");
    }

    #[test]
    fn tool_calls_upsert_et_orphelin() {
        let mut tl = Timeline::new();
        tl.apply(&json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "avant" } }), &at("1"));
        tl.apply(&json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Lire", "kind": "read", "status": "weird" }), &at("1"));
        tl.apply(&json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed", "content": [] }), &at("1"));
        tl.apply(&json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Lire x" }), &at("1"));
        let EntryKind::Tool(t) = &tl.entries[1].kind else { panic!() };
        assert_eq!((t.title.as_str(), t.kind, t.status), ("Lire x", ToolKind::Read, ToolStatus::Completed));
        // Le message d'avant est clos : un nouveau chunk ouvre une bulle.
        tl.apply(&json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "après" } }), &at("1"));
        assert_eq!(tl.entries.len(), 3);

        tl.apply(&json!({ "sessionUpdate": "tool_call_update", "toolCallId": "zz" }), &at("1"));
        let EntryKind::Tool(t) = &tl.entries[3].kind else { panic!() };
        assert_eq!((t.tool_call_id.as_str(), t.status), ("zz", ToolStatus::Failed));
    }

    #[test]
    fn permission_puis_resolution() {
        let mut tl = Timeline::new();
        let req = json!({
            "requestId": "r1",
            "toolCall": { "toolCallId": "t1", "title": "Écrire" },
            "options": [{ "optionId": "allow", "name": "Autoriser" }],
        });
        let changes = tl.apply(&req, &at("1"));
        assert_eq!(changes.len(), 2);
        assert_eq!(tl.pending_permissions().count(), 1);
        assert_eq!(tl.resolve_permission("r1", Some("allow".into()), None, None, true).len(), 1);
        assert!(tl.find_permission("r1").unwrap().pending_option_id.is_some());
        tl.apply(&json!({ "sessionUpdate": "zra/permission_resolved", "requestId": "r1", "optionId": "allow" }), &at("2"));
        let p = tl.find_permission("r1").unwrap();
        assert!(p.resolved);
        assert_eq!((p.outcome.as_deref(), p.by), (Some("Autoriser"), Some(ResolvedBy::Desktop)));
        assert!(tl.resolve_permission("r1", None, None, None, false).is_empty());
    }

    #[test]
    fn inconnu_en_bloc_brut_et_etat_de_session() {
        let mut tl = Timeline::new();
        tl.apply(&json!({ "sessionUpdate": "futur_truc", "x": 1 }), &at("1"));
        let EntryKind::Raw(raw) = &tl.entries[0].kind else { panic!() };
        assert_eq!(raw.kind, "futur_truc");

        assert!(tl.apply(&json!({ "sessionUpdate": "current_mode_update", "currentModeId": "plan" }), &at("1")).is_empty());
        assert_eq!(tl.current_mode_id.as_deref(), Some("plan"));
        tl.apply(&json!({ "sessionUpdate": "usage_update", "used": 10, "size": 100, "cost": { "amount": 0.5 } }), &at("1"));
        tl.apply(&json!({ "sessionUpdate": "usage_update", "used": 20, "size": 100 }), &at("1"));
        let usage = tl.usage.as_ref().unwrap();
        assert_eq!((usage.used, usage.cost.as_ref().unwrap().amount), (20.0, 0.5));
        tl.apply(&json!({ "sessionUpdate": "session_info_update", "title": "Titre" }), &at("1"));
        tl.apply(&json!({ "sessionUpdate": "session_info_update", "updatedAt": "d" }), &at("1"));
        assert_eq!(tl.info.title.as_deref(), Some("Titre"));
        tl.apply(&json!({ "sessionUpdate": "session_info_update", "title": null }), &at("1"));
        assert!(tl.info.title.is_none());
        assert_eq!(tl.entries.len(), 1);
    }

    #[test]
    fn terminal_par_meta() {
        let mut tl = Timeline::new();
        tl.apply(
            &json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "content": [{ "type": "terminal", "terminalId": "term" }],
                     "_meta": { "terminal_info": { "terminal_id": "term", "cwd": "/w" } } }),
            &at("1"),
        );
        let changes = tl.apply(
            &json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "_meta": { "terminal_output": { "terminal_id": "term", "data": "ok\n" } } }),
            &at("2"),
        );
        assert_eq!(changes.len(), 2);
        tl.apply(
            &json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "_meta": { "terminal_exit": { "terminal_id": "term", "exit_code": 0 } } }),
            &at("3"),
        );
        let term = &tl.terminals["term"];
        assert_eq!(term.output, "ok\n");
        assert_eq!((term.cwd.as_deref(), term.started_at.as_deref(), term.ended_at.as_deref()), (Some("/w"), Some("1"), Some("3")));
        assert_eq!(term.exit_status.as_ref().unwrap().exit_code, Some(0));
    }

    #[test]
    fn plan_et_elicitation() {
        let mut tl = Timeline::new();
        tl.apply(&json!({ "sessionUpdate": "plan", "entries": [{ "content": "a" }] }), &at("1"));
        let changes = tl.apply(&json!({ "sessionUpdate": "plan", "entries": [{ "content": "a" }, { "content": "b" }] }), &at("1"));
        assert!(matches!(changes[..], [Change::Update(_)]));
        tl.apply(&json!({ "sessionUpdate": "zra/elicitation", "requestId": "q1", "message": "?" }), &at("1"));
        tl.apply(&json!({ "sessionUpdate": "zra/elicitation", "requestId": "q1", "message": "?" }), &at("1"));
        assert_eq!(tl.pending_elicitations().count(), 1);
        tl.apply(&json!({ "sessionUpdate": "zra/elicitation_resolved", "requestId": "q1", "action": "accept", "by": "desktop" }), &at("2"));
        assert_eq!(tl.pending_elicitations().count(), 0);
        let answered = tl.find_elicitation("q1").unwrap();
        assert_eq!((answered.action, answered.by), (Some(ElicitationAction::Accept), Some(ResolvedBy::Desktop)));
    }
}
