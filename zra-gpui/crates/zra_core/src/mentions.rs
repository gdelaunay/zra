//! Liens de mention `[@nom](file:///…)` (port de `zra-client/js/mentions.js`,
//! lui-même port de `parse_mention_links` de Zed). Ici, juste ce que le store
//! utilise ; le reste (saisie, complétion) arrivera avec le composer.

const FILE_SCHEME: &str = "file://";

pub struct MentionLink {
    pub start: usize,
    pub end: usize,
    pub name: String,
    pub uri: String,
}

/// Fermant correspondant à l'ouvrant en `start`, imbrication comprise.
fn matching_bracket(text: &str, start: usize, open: u8, close: u8) -> Option<usize> {
    let mut depth = 0i32;
    for (index, &byte) in text.as_bytes().iter().enumerate().skip(start) {
        if byte == open {
            depth += 1;
        } else if byte == close {
            depth -= 1;
            if depth == 0 {
                return Some(index);
            }
        }
    }
    None
}

/// Le reste de l'URI après `file://` (casse ignorée), si c'en est un.
fn strip_file_scheme(uri: &str) -> Option<&str> {
    let scheme = uri.get(..FILE_SCHEME.len())?;
    scheme.eq_ignore_ascii_case(FILE_SCHEME).then(|| &uri[FILE_SCHEME.len()..])
}

/// Liens `[@nom](uri)` du texte ; seuls les URI `file://` sont des mentions.
pub fn parse_mention_links(text: &str) -> Vec<MentionLink> {
    let mut links = Vec::new();
    let mut from = 0;
    while let Some(found) = text[from..].find("[@") {
        let start = from + found;
        let Some(name_end) = matching_bracket(text, start, b'[', b']') else {
            from = start + 2;
            continue;
        };
        if text.as_bytes().get(name_end + 1) != Some(&b'(') {
            from = name_end + 1;
            continue;
        }
        let Some(uri_end) = matching_bracket(text, name_end + 1, b'(', b')') else {
            from = name_end + 1;
            continue;
        };
        let uri = &text[name_end + 2..uri_end];
        if strip_file_scheme(uri).is_some() {
            links.push(MentionLink { start, end: uri_end + 1, name: text[start + 2..name_end].to_string(), uri: uri.to_string() });
        }
        from = uri_end + 1;
    }
    links
}

/// URI `file://` → chemin absolu (décodé, slashes avant, lecteur Windows sans `/`).
pub fn uri_to_path(uri: &str) -> Option<String> {
    let rest = strip_file_scheme(uri).unwrap_or(uri);
    let mut path = percent_encoding::percent_decode_str(rest).decode_utf8().ok()?.replace('\\', "/");
    if let [b'/', drive, b':', b'/', ..] = path.as_bytes()
        && drive.is_ascii_alphabetic()
    {
        path.remove(0);
    }
    (!path.is_empty()).then_some(path)
}

/// Nom affichable d'un URI de mention : dernier segment du chemin.
pub fn uri_name(uri: &str) -> String {
    let Some(path) = uri_to_path(uri) else { return String::new() };
    let clean = path.strip_suffix('/').unwrap_or(&path);
    clean.rsplit('/').next().unwrap_or(clean).to_string()
}

/// Texte où chaque lien de mention est réduit à son nom.
pub fn mention_names(text: &str) -> String {
    let links = parse_mention_links(text);
    if links.is_empty() {
        return text.to_string();
    }
    let mut out = String::new();
    let mut last = 0;
    for link in links {
        out.push_str(&text[last..link.start]);
        out.push_str(&link.name);
        last = link.end;
    }
    out.push_str(&text[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liens_et_noms() {
        let text = "voir [@a [b]](file:///C:/x/a%20b.rs) et [@web](https://x) [@d](file:///home/me/dir/)";
        let links = parse_mention_links(text);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].name, "a [b]");
        assert_eq!(uri_to_path(&links[0].uri).as_deref(), Some("C:/x/a b.rs"));
        assert_eq!(uri_name(&links[1].uri), "dir");
        assert_eq!(mention_names(text), "voir a [b] et [@web](https://x) d");
    }

    #[test]
    fn uri_non_ascii_sans_panique() {
        // Le 7e octet tombe au milieu de « é » : l'ancien découpage paniquait.
        assert!(parse_mention_links("[@a](file:/é)").is_empty());
        assert_eq!(uri_to_path("file:/é"), Some("file:/é".into()));
    }
}
