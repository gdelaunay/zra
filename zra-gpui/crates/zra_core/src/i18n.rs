//! Textes fr/en, même mécanique que le tray (`zra-tray/src/i18n.rs`) : le
//! français est la clé, écrit dans le code ; l'anglais vient du catalogue
//! embarqué `zra-gpui/i18n/en.json`. Valeurs interpolées : {0}, {1}… ; texte
//! absent du catalogue (ou vide) : repli sur le français.
//! Complétude vérifiée par `scripts/i18n-test.mjs` (brique « gpui »).

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

const EN_JSON: &str = include_str!("../../../i18n/en.json");

static CATALOG: OnceLock<HashMap<String, String>> = OnceLock::new();
static LANGUAGE: OnceLock<Language> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "fr")]
    French,
    #[serde(rename = "en")]
    English,
}

fn catalog() -> &'static HashMap<String, String> {
    CATALOG.get_or_init(|| {
        serde_json::from_str(EN_JSON).unwrap_or_else(|error| {
            log::error!("[i18n] catalogue anglais illisible, textes en français ({error})");
            HashMap::new()
        })
    })
}

/// Français si la langue du navigateur commence par « fr », anglais sinon.
pub fn resolve(navigator_language: &str) -> Language {
    if navigator_language.trim().to_ascii_lowercase().starts_with("fr") { Language::French } else { Language::English }
}

/// Fixée une fois, au démarrage ; changer de langue recharge l'app.
pub fn set_language(language: Language) {
    if LANGUAGE.set(language).is_err() {
        log::warn!("[i18n] langue déjà fixée, {language:?} ignorée");
    }
}

pub fn language() -> Language {
    LANGUAGE.get().copied().unwrap_or(Language::French)
}

/// Remplace {0}, {1}… par les valeurs (les accolades sans chiffre restent).
fn subst(text: &str, args: &[String]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        let value = (digits > 0 && after.as_bytes().get(digits) == Some(&b'}'))
            .then(|| after[..digits].parse::<usize>().ok().and_then(|index| args.get(index)))
            .flatten();
        match value {
            Some(value) => {
                out.push_str(value);
                rest = &after[digits + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn translate(language: Language, catalog: &HashMap<String, String>, key: &str, args: &[String]) -> String {
    let text = match language {
        Language::English => catalog.get(key).filter(|text| !text.is_empty()).map(String::as_str).unwrap_or(key),
        Language::French => key,
    };
    subst(text, args)
}

pub fn message(key: &str, args: &[String]) -> String {
    translate(language(), catalog(), key, args)
}

/// `tr!` : la clé française, puis les valeurs (`Display`) substituées aux {n}.
#[macro_export]
macro_rules! tr {
    ($key:expr) => { $crate::i18n::message($key, &[]) };
    ($key:expr, $($arg:expr),+ $(,)?) => {
        $crate::i18n::message($key, &[$($arg.to_string()),+])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn langue_resolue() {
        assert_eq!(resolve("fr-FR"), Language::French);
        assert_eq!(resolve("FR"), Language::French);
        assert_eq!(resolve("en-US"), Language::English);
        assert_eq!(resolve(""), Language::English);
    }

    #[test]
    fn substitution_et_repli() {
        let catalog: HashMap<String, String> = [("Bonjour {0}".into(), "Hello {0}".into()), ("Vide".into(), String::new())]
            .into_iter()
            .collect();
        let args = ["Ana".to_string()];
        assert_eq!(translate(Language::English, &catalog, "Bonjour {0}", &args), "Hello Ana");
        assert_eq!(translate(Language::French, &catalog, "Bonjour {0}", &args), "Bonjour Ana");
        assert_eq!(translate(Language::English, &catalog, "Vide", &[]), "Vide");
        assert_eq!(subst("{x} {0} {9} {", &args), "{x} Ana {9} {");
    }
}
