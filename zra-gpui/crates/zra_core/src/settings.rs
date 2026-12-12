//! Réglages persistés et adresses des postes (port de `settings.js`).
//!
//! Même clé de stockage que la PWA (`zra.settings.v2`) : postes et jetons
//! d'appairage déjà enregistrés sont repris tels quels.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::ops::RangeInclusive;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::Platform;
use crate::i18n::Language;
use crate::protocol::SendMode;
use crate::tr;

pub const SETTINGS_KEY: &str = "zra.settings.v2";
/// Port du daemon quand l'adresse n'en donne pas.
pub const DEFAULT_PORT: u16 = 7777;
const TEXT_SCALE_RANGE: RangeInclusive<f64> = 0.5..=2.0;
/// Longueur, en chiffres base 36, de la partie aléatoire de l'identifiant de client.
const CLIENT_ID_DIGITS: i32 = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IconSet {
    #[default]
    Default,
    ColoredDark,
    ColoredLight,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThreadFilter {
    #[default]
    All,
    Live,
    Archived,
}

/// Poste enregistré : la cible (IP ou adresse) est la seule référence
/// persistée ; l'URL de connexion se recalcule selon le mode (`machine_url`).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedMachine {
    pub id: String,
    pub target: String,
    pub label: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub machines: Vec<SavedMachine>,
    /// `None` = mode auto : thème clair/sombre selon le système.
    pub theme: Option<String>,
    /// `None` : langue du navigateur.
    pub language: Option<Language>,
    /// Échelle des tailles de police (confort mobile) ; 1 = tailles de base.
    pub text_scale: f64,
    pub icon_set: IconSet,
    pub client_id: String,
    pub default_send_mode: SendMode,
    /// Faux : comme Zed, réflexions dépliées pendant leur écriture seulement.
    pub always_show_thoughts: bool,
    /// Faux : comme Zed, seuls diffs, terminaux et autorisations en attente sont dépliés.
    pub expand_tools: bool,
    pub thread_filter: ThreadFilter,
    pub notifications: bool,
    pub turn_end_sound: bool,
    pub last_thread: Option<String>,
    /// Jetons d'appairage, par cible de poste.
    pub tokens: BTreeMap<String, String>,
}

/// Champ des réglages stockés ; absent ou invalide : `None`.
fn field<T: DeserializeOwned>(stored: &Value, key: &str) -> Option<T> {
    serde_json::from_value(stored.get(key)?.clone()).ok()
}

fn base36(mut number: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let base = DIGITS.len() as u64;
    let mut reversed = Vec::new();
    loop {
        reversed.push(char::from(DIGITS[(number % base) as usize]));
        number /= base;
        if number == 0 {
            break;
        }
    }
    reversed.iter().rev().collect()
}

impl Settings {
    /// Lecture tolérante : valeur absente ou invalide = défaut.
    pub fn load(platform: &dyn Platform) -> Self {
        let stored = platform
            .storage_get(SETTINGS_KEY)
            .and_then(|text| {
                serde_json::from_str::<Value>(&text)
                    .inspect_err(|error| log::warn!("[settings] réglages illisibles, valeurs par défaut ({error})"))
                    .ok()
            })
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));

        // Entrée par entrée : un jeton invalide ne fait pas perdre les autres.
        let mut tokens: BTreeMap<String, String> = stored
            .get("tokens")
            .and_then(Value::as_object)
            .map(|entries| entries.iter().filter_map(|(target, token)| Some((target.clone(), token.as_str()?.to_string()))).collect())
            .unwrap_or_default();
        let mut machines: Vec<SavedMachine> = Vec::new();
        for saved in stored.get("machines").and_then(Value::as_array).into_iter().flatten() {
            let url = saved.get("url").and_then(Value::as_str).unwrap_or("");
            // Ancien format : URL construite (`…/to/<ip>`) → cible extraite.
            let target = saved
                .get("target")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| relay_route(url).unwrap_or(url).to_string());
            if target.is_empty() || machines.iter().any(|machine| machine.target == target) {
                continue;
            }
            // Jetons anciennement par URL → par cible.
            if !url.is_empty()
                && url != target
                && !tokens.contains_key(&target)
                && let Some(token) = tokens.remove(url)
            {
                tokens.insert(target.clone(), token);
            }
            machines.push(SavedMachine {
                id: saved.get("id").and_then(Value::as_str).unwrap_or_default().to_string(),
                target,
                label: saved.get("label").and_then(Value::as_str).map(str::to_string),
            });
        }

        let client_id = field::<String>(&stored, "clientId").filter(|id| !id.is_empty()).unwrap_or_else(|| {
            let random = platform.random() * 36f64.powi(CLIENT_ID_DIGITS);
            format!("zra-{}", base36(random as u64))
        });

        Self {
            machines,
            theme: field(&stored, "theme"),
            language: field(&stored, "lang"),
            text_scale: field(&stored, "textScale").filter(|scale| TEXT_SCALE_RANGE.contains(scale)).unwrap_or(1.0),
            icon_set: field(&stored, "iconSet").unwrap_or_default(),
            client_id,
            default_send_mode: field(&stored, "defaultSendMode").unwrap_or_default(),
            always_show_thoughts: field(&stored, "alwaysShowThoughts").unwrap_or(false),
            expand_tools: field(&stored, "expandTools").unwrap_or(false),
            thread_filter: field(&stored, "threadFilter").unwrap_or_default(),
            notifications: field(&stored, "notifications").unwrap_or(false),
            turn_end_sound: field(&stored, "turnEndSound").unwrap_or(true),
            last_thread: field::<String>(&stored, "lastThread").filter(|thread| !thread.is_empty()),
            tokens,
        }
    }

    pub fn persist(&self, platform: &dyn Platform) {
        let machines: Vec<Value> =
            self.machines.iter().map(|machine| json!({ "id": machine.id, "target": machine.target, "label": machine.label })).collect();
        let value = json!({
            "machines": machines,
            "theme": self.theme,
            "lang": self.language.map_or_else(|| json!("auto"), |language| json!(language)),
            "textScale": self.text_scale,
            "iconSet": self.icon_set,
            "clientId": self.client_id,
            "defaultSendMode": self.default_send_mode,
            "alwaysShowThoughts": self.always_show_thoughts,
            "expandTools": self.expand_tools,
            "threadFilter": self.thread_filter,
            "notifications": self.notifications,
            "turnEndSound": self.turn_end_sound,
            "lastThread": self.last_thread,
            "tokens": self.tokens,
        });
        platform.storage_set(SETTINGS_KEY, &value.to_string());
    }

    /// Enregistre un poste saisi ; l'appelant persiste.
    pub fn add_machine(&mut self, input: &str, label: Option<String>, page: &Page, now_ms: u64) -> Result<SavedMachine, String> {
        let target = parse_target(input, page).ok_or_else(|| tr!("Adresse invalide."))?;
        if self.machines.iter().any(|machine| machine.target == target) {
            return Err(tr!("Poste déjà enregistré."));
        }
        let label = label.filter(|label| !label.is_empty()).or_else(|| machine_url(&target, page).map(|url| host_label(&url)));
        let machine = SavedMachine { id: format!("m{}", base36(now_ms)), target, label };
        self.machines.push(machine.clone());
        Ok(machine)
    }

    pub fn remove_machine(&mut self, id: &str) {
        self.machines.retain(|machine| machine.id != id);
    }

    pub fn rename_machine(&mut self, id: &str, label: &str) {
        if let Some(machine) = self.machines.iter_mut().find(|machine| machine.id == id) {
            machine.label = Some(label.to_string());
        }
    }

    pub fn token_for(&self, target: &str) -> Option<&String> {
        self.tokens.get(target)
    }

    pub fn set_token(&mut self, target: &str, token: Option<String>) {
        match token {
            Some(token) => self.tokens.insert(target.to_string(), token),
            None => self.tokens.remove(target),
        };
    }
}

/// La page qui sert le client : son adresse, et qui la sert.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    /// `http:` ou `https:` (avec les deux-points, comme `location.protocol`).
    pub protocol: String,
    pub hostname: String,
    pub port: String,
    pub origin: String,
    /// Servie par `zra-relay` (marqueur `/zra-relay`) : les postes se joignent par `/to/<ip>`.
    pub relay: bool,
    /// Servie par un daemon (marqueur `/zra-daemon`).
    pub daemon_origin: bool,
}

/// `…/to/<cible>` d'une URL du relais.
fn relay_route(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://"))?;
    let path = &rest[rest.find('/')?..];
    let route = path.strip_prefix("/to/")?;
    let end = route.find('/').unwrap_or(route.len());
    (end > 0).then(|| &route[..end])
}

/// IPv4 littérale — le relais ne vise que ça (pas de DNS).
fn is_ipv4(host: &str) -> bool {
    host.parse::<Ipv4Addr>().is_ok()
}

fn has_scheme(address: &str) -> bool {
    let lower = address.get(..8).unwrap_or(address).to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// Port écrit dans l'adresse (`hôte:port`), même s'il est le port par défaut.
fn explicit_port(address: &str) -> bool {
    let Some(rest) = address.find("://").map(|index| &address[index + 3..]) else { return false };
    let after_host = if rest.starts_with('[') {
        match rest.find(']') {
            Some(index) => &rest[index + 1..],
            None => return false,
        }
    } else {
        match rest.find(['/', ':']) {
            Some(index) => &rest[index..],
            None => return false,
        }
    };
    after_host.strip_prefix(':').is_some_and(|port| port.starts_with(|character: char| character.is_ascii_digit()))
}

/// Cible d'un poste, indépendante du mode de service.
/// Relais : IP littérale, port explicite gardé (`IP:port`, port par défaut omis).
/// Direct : adresse normalisée — sans schéma, celui de la page ; sans port,
/// `DEFAULT_PORT` en HTTP, 443 en HTTPS (reverse proxy) ; chemin du proxy gardé.
pub fn parse_target(input: &str, page: &Page) -> Option<String> {
    let mut address = input.trim().to_string();
    if address.is_empty() {
        return None;
    }
    if !has_scheme(&address) {
        address = format!("{}://{address}", if page.protocol == "https:" { "https" } else { "http" });
    }
    let mut url = url::Url::parse(&address).ok()?;
    let explicit = explicit_port(&address);
    if page.relay {
        let host = url.host_str()?.to_string();
        if !is_ipv4(&host) {
            return None;
        }
        if !explicit {
            return Some(host);
        }
        // Port par défaut du schéma écrit tel quel (`:80`) : refusé, comme la PWA.
        let port = url.port()?;
        return Some(if port == DEFAULT_PORT { host } else { format!("{host}:{port}") });
    }
    if !explicit && url.scheme() == "http" {
        url.set_port(Some(DEFAULT_PORT)).ok()?;
    }
    let path = url.path().trim_end_matches('/').to_string();
    Some(format!("{}{path}", url.origin().ascii_serialization()))
}

/// URL de connexion d'une cible, selon le mode courant — jamais persistée.
pub fn machine_url(target: &str, page: &Page) -> Option<String> {
    if target.is_empty() {
        return None;
    }
    if page.relay {
        // Cible nue du relais : IP, ou IP:port.
        let (host, port) = target.split_once(':').unwrap_or((target, ""));
        if is_ipv4(host) && (port.is_empty() || port.bytes().all(|byte| byte.is_ascii_digit())) {
            return Some(format!("{}/to/{target}", page.origin));
        }
        if let Ok(url) = url::Url::parse(target)
            && let Some(host) = url.host_str().filter(|host| is_ipv4(host))
        {
            let port = url.port().filter(|port| *port != DEFAULT_PORT).map(|port| format!(":{port}")).unwrap_or_default();
            return Some(format!("{}/to/{host}{port}", page.origin));
        }
        return Some(target.to_string());
    }
    if has_scheme(target) {
        return Some(target.to_string());
    }
    // IP nue (saisie en mode relais) : schéma de la page ; sans port,
    // `DEFAULT_PORT` en http, 443 en https.
    if page.protocol == "https:" {
        return Some(format!("https://{target}"));
    }
    if target.contains(':') {
        return Some(format!("http://{target}"));
    }
    Some(format!("http://{target}:{DEFAULT_PORT}"))
}

/// Saisie utilisateur → URL de connexion dans le mode courant.
pub fn normalize_url(input: &str, page: &Page) -> Option<String> {
    machine_url(&parse_target(input, page)?, page)
}

/// Nom par défaut d'un poste : l'IP visée par le relais, sinon l'hôte.
pub fn host_label(url: &str) -> String {
    if let Some(route) = relay_route(url) {
        return route.to_string();
    }
    url::Url::parse(url).ok().and_then(|parsed| parsed.host_str().map(str::to_string)).unwrap_or_else(|| url.to_string())
}

/// Poste implicite, déduit de la page — confort, jamais une hypothèse :
/// servie par un daemon, c'est lui ; en local sans marqueur, daemon supposé
/// sur `DEFAULT_PORT` ; ailleurs sur ce port, l'origine (proxy par poste).
#[derive(Clone, Debug, PartialEq)]
pub struct ImplicitMachine {
    pub url: String,
    pub label: String,
}

pub fn origin_machine(page: &Page) -> Option<ImplicitMachine> {
    if !page.protocol.starts_with("http") || page.relay {
        return None;
    }
    let local = ["localhost", "127.0.0.1", "[::1]"].contains(&page.hostname.as_str());
    let url = if page.daemon_origin {
        page.origin.clone()
    } else if local {
        format!("{}//{}:{DEFAULT_PORT}", page.protocol, page.hostname)
    } else if page.port == DEFAULT_PORT.to_string() {
        page.origin.clone()
    } else {
        return None;
    };
    let label = if local { tr!("Ce poste") } else { page.hostname.clone() };
    Some(ImplicitMachine { url, label })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakePlatform;

    fn direct(protocol: &str) -> Page {
        Page { protocol: protocol.into(), hostname: "zra.example".into(), origin: format!("{}//zra.example", protocol), ..Default::default() }
    }

    fn relay() -> Page {
        Page { relay: true, ..direct("https:") }
    }

    #[test]
    fn cibles_directes() {
        let http = direct("http:");
        assert_eq!(parse_target("192.168.1.5", &http).as_deref(), Some("http://192.168.1.5:7777"));
        assert_eq!(parse_target("192.168.1.5:8080/", &http).as_deref(), Some("http://192.168.1.5:8080"));
        assert_eq!(parse_target("poste.lan", &direct("https:")).as_deref(), Some("https://poste.lan"));
        assert_eq!(parse_target("https://Poste.lan:443/zra/", &http).as_deref(), Some("https://poste.lan/zra"));
        assert_eq!(parse_target("  ", &http), None);
    }

    #[test]
    fn cibles_du_relais() {
        let r = relay();
        assert_eq!(parse_target("10.0.0.2", &r).as_deref(), Some("10.0.0.2"));
        assert_eq!(parse_target("http://10.0.0.2:7777", &r).as_deref(), Some("10.0.0.2"));
        assert_eq!(parse_target("10.0.0.2:8000", &r).as_deref(), Some("10.0.0.2:8000"));
        assert_eq!(parse_target("poste.lan", &r), None);
        assert_eq!(machine_url("10.0.0.2:8000", &r).as_deref(), Some("https://zra.example/to/10.0.0.2:8000"));
        assert_eq!(machine_url("http://10.0.0.2:7777", &r).as_deref(), Some("https://zra.example/to/10.0.0.2"));
        assert_eq!(machine_url("https://poste.lan", &r).as_deref(), Some("https://poste.lan"));
        // Cible du relais relue sous un daemon : règles directes.
        assert_eq!(machine_url("10.0.0.2", &direct("http:")).as_deref(), Some("http://10.0.0.2:7777"));
        assert_eq!(host_label("https://zra.example/to/10.0.0.2"), "10.0.0.2");
    }

    #[test]
    fn poste_implicite() {
        let local = Page { protocol: "http:".into(), hostname: "localhost".into(), port: "8080".into(), origin: "http://localhost:8080".into(), ..Default::default() };
        assert_eq!(origin_machine(&local).unwrap().url, "http://localhost:7777");
        let daemon = Page { protocol: "http:".into(), hostname: "10.0.0.2".into(), port: "9000".into(), origin: "http://10.0.0.2:9000".into(), daemon_origin: true, ..Default::default() };
        assert_eq!(origin_machine(&daemon).unwrap(), ImplicitMachine { url: "http://10.0.0.2:9000".into(), label: "10.0.0.2".into() });
        assert!(origin_machine(&direct("https:")).is_none());
        assert!(origin_machine(&relay()).is_none());
    }

    #[test]
    fn reprise_des_reglages_de_la_pwa() {
        let p = FakePlatform::default();
        p.storage_set(
            SETTINGS_KEY,
            r#"{"machines":[{"id":"m1","url":"https://zra.example/to/10.0.0.2","label":"Desk"},{"id":"m2","target":"10.0.0.2"}],
                "tokens":{"https://zra.example/to/10.0.0.2":"tok"},"clientId":"zra-abc","lang":"de","textScale":9,"turnEndSound":false}"#,
        );
        let settings = Settings::load(&p);
        assert_eq!(settings.machines, [SavedMachine { id: "m1".into(), target: "10.0.0.2".into(), label: Some("Desk".into()) }]);
        assert_eq!(settings.token_for("10.0.0.2").map(String::as_str), Some("tok"));
        assert_eq!(
            (settings.client_id.as_str(), settings.language, settings.text_scale, settings.turn_end_sound),
            ("zra-abc", None, 1.0, false)
        );
        settings.persist(&p);
        assert_eq!(Settings::load(&p), settings);
    }

    #[test]
    fn enumerations_lues_et_ecrites_comme_la_pwa() {
        let p = FakePlatform::default();
        p.storage_set(SETTINGS_KEY, r#"{"lang":"en","iconSet":"colored-dark","threadFilter":"archived","defaultSendMode":"interrupt"}"#);
        let settings = Settings::load(&p);
        assert_eq!(
            (settings.language, settings.icon_set, settings.thread_filter, settings.default_send_mode),
            (Some(Language::English), IconSet::ColoredDark, ThreadFilter::Archived, SendMode::Interrupt)
        );
        settings.persist(&p);
        let stored: Value = serde_json::from_str(&p.storage_get(SETTINGS_KEY).unwrap()).unwrap();
        assert_eq!((stored["lang"].as_str(), stored["iconSet"].as_str()), (Some("en"), Some("colored-dark")));
    }

    #[test]
    fn ajout_de_poste() {
        let p = FakePlatform::default();
        let mut s = Settings::load(&p);
        assert!(s.client_id.starts_with("zra-"));
        let m = s.add_machine("192.168.1.5", None, &direct("http:"), 1_700_000_000_000).unwrap();
        assert_eq!((m.target.as_str(), m.label.as_deref()), ("http://192.168.1.5:7777", Some("192.168.1.5")));
        assert!(s.add_machine("http://192.168.1.5:7777/", None, &direct("http:"), 1).is_err());
    }
}
