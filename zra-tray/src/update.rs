// Updates (5.4) : deux canaux — stable (dernière release sans suffixe) et dev
// (plus haute version semver, pré-versions `-dev.N` et `-rc.N` comprises) —
// lus sur les forges (Forgejo source, GitHub miroir en repli). Les updates
// ne font que monter ; le retour au stable (action de la console) installe la
// dernière stable, même plus ancienne. L'exe standalone (binaire tray +
// archive « app » embarquée) est téléchargé en arrière-plan si les mises à
// jour automatiques sont activées (défaut), puis appliqué au prochain arrêt
// ou redémarrage : le code est remplacé (`replace_app`), `app/.zra` et
// `app/zra.config.json` sont préservés. Sous Windows l'exe vivant est
// verrouillé : il est renommé (possible à chaud), le neuf posé à la place,
// l'ancien supprimé après exit par un script détaché qui relance le tray.
// Sous Linux, `exec` remplace le processus en place (même pid — l'unité
// systemd ne voit rien).
//
// Layout dépôt (contributeur) : pas d'update par le tray — le code vient de
// git, l'écraser serait une surprise. La console le dit.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::Paths;
use crate::i18n::tr;

const REPO: &str = "gdelaunay/zra";
/// (nom, serveur, API) — la forge source d'abord, le miroir en repli.
const FORGES: [(&str, &str, &str); 2] = [
    ("Forgejo", "https://forgejo.gdelaunay.fr", "https://forgejo.gdelaunay.fr/api/v1"),
    ("GitHub", "https://github.com", "https://api.github.com"),
];

/// Triple de la plateforme, tel que nommé par la CI (assets de release).
pub fn target_triple() -> Option<&'static str> {
    match (std::env::consts::ARCH, std::env::consts::OS) {
        ("x86_64", "windows") => Some("x86_64-pc-windows-msvc"),
        ("x86_64", "linux") => Some("x86_64-unknown-linux-gnu"),
        ("aarch64", "linux") => Some("aarch64-unknown-linux-gnu"),
        _ => None,
    }
}

/// Identifiant de pré-version semver : numérique ou alphanumérique.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum PreId {
    // Ordre des variantes = ordre semver : numérique < alphanumérique.
    Num(u64),
    Alpha(String),
}

/// Version semver (métadonnées de build `+…` ignorées).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    core: (u64, u64, u64),
    pre: Vec<PreId>,
}

impl Version {
    pub fn is_stable(&self) -> bool {
        self.pre.is_empty()
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        self.core.cmp(&other.core).then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Equal,
            (true, false) => Greater, // 1.0.0 > 1.0.0-rc.1
            (false, true) => Less,
            (false, false) => self.pre.cmp(&other.pre), // lexicographique, le plus court d'abord
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// « v0.7.1 » → 0.7.1, « v1.0.0-dev.3 » → 1.0.0-dev.3. None si ce n'est pas
/// du semver.
pub fn parse_version(tag: &str) -> Option<Version> {
    let s = tag.trim().trim_start_matches('v');
    let s = s.split_once('+').map_or(s, |(v, _)| v);
    let (core, pre) = match s.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (s, None),
    };
    let mut parts = core.split('.');
    let num = |p: Option<&str>| -> Option<u64> {
        let p = p?;
        (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())).then(|| p.parse().ok())?
    };
    let core = (num(parts.next())?, num(parts.next())?, num(parts.next())?);
    if parts.next().is_some() {
        return None;
    }
    let pre = match pre {
        None => Vec::new(),
        Some(pre) => pre
            .split('.')
            .map(|id| {
                if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                    None
                } else if id.bytes().all(|b| b.is_ascii_digit()) {
                    id.parse().ok().map(PreId::Num)
                } else {
                    Some(PreId::Alpha(id.to_string()))
                }
            })
            .collect::<Option<_>>()?,
    };
    Some(Version { core, pre })
}

pub fn newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Canal de mises à jour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    #[default]
    Stable,
    Dev,
}

/// Layout « app » (archive grand public) : l'exe est à côté de `app/`, la
/// racine du tray. Layout dépôt : l'exe vit dans `.zra/bin/` ou `target/`.
pub fn is_app_layout(paths: &Paths) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    paths.root.file_name().map(|n| n == "app").unwrap_or(false)
        && exe.parent().is_some()
        && exe.parent() == paths.root.parent()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    /// Mises à jour automatiques : défaut activé (conception).
    #[serde(default = "yes")]
    pub auto_update: bool,
    #[serde(default)]
    pub channel: Channel,
    /// Version téléchargée, prête à installer (dossier dans .zra/updates/).
    #[serde(default)]
    pub pending: Option<String>,
    #[serde(default)]
    pub latest: Option<String>,
    #[serde(default)]
    pub last_check: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

fn yes() -> bool {
    true
}

impl Default for UpdateState {
    fn default() -> Self {
        Self {
            auto_update: true,
            channel: Channel::Stable,
            pending: None,
            latest: None,
            last_check: None,
            error: None,
        }
    }
}

impl UpdateState {
    pub fn load(paths: &Paths) -> Self {
        let mut st: Self = fs::read_to_string(state_file(paths))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        // Dossier pending disparu (nettoyage manuel…) : ne pas le promettre.
        if st.pending.is_some() && !pending_dir(paths, st.pending.as_deref().unwrap()).is_dir() {
            st.pending = None;
        }
        st
    }

    pub fn save(&self, paths: &Paths) {
        let _ = fs::create_dir_all(updates_dir(paths));
        let _ = fs::write(state_file(paths), serde_json::to_string_pretty(self).unwrap() + "\n");
    }

    /// Change de canal : une version déjà téléchargée pour l'autre canal
    /// n'est plus installée.
    pub fn set_channel(paths: &Paths, channel: Channel) {
        let mut st = Self::load(paths);
        if st.channel == channel {
            return;
        }
        st.channel = channel;
        st.pending = None;
        st.latest = None;
        st.error = None;
        cleanup_pending(paths);
        st.save(paths);
    }
}

fn updates_dir(paths: &Paths) -> PathBuf {
    paths.zra.join("updates")
}

fn state_file(paths: &Paths) -> PathBuf {
    updates_dir(paths).join("state.json")
}

/// Dossier extrait d'une version : `.zra/updates/pending-<version>/` — il
/// contient le dossier racine du zip (`zra-<version>-<target>/`).
fn pending_dir(paths: &Paths, version: &str) -> PathBuf {
    updates_dir(paths).join(format!("pending-{version}"))
}

/// Le dossier racine extrait (exe + app/) d'un pending, s'il existe encore.
pub fn pending_inner(paths: &Paths, version: &str) -> Option<PathBuf> {
    let dir = pending_dir(paths, version);
    fs::read_dir(dir).ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.is_dir())
}

fn agent(timeout: Duration) -> ureq::Agent {
    let connector = native_tls::TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .build()
        .expect("connecteur TLS");
    ureq::AgentBuilder::new()
        .timeout(timeout)
        .tls_connector(std::sync::Arc::new(connector))
        .build()
}

fn get_json(url: &str, label: &str) -> Result<Value, String> {
    let body = agent(Duration::from_secs(20))
        .get(url)
        .set("Accept", "application/json")
        .call()
        .map_err(|e| tr!("{0} : {1}", label, e))?
        .into_string()
        .map_err(|e| tr!("lecture : {0}", e))?;
    serde_json::from_str(&body).map_err(|e| tr!("JSON : {0}", e))
}

/// Stable : `releases/latest` (les forges en excluent les pré-versions).
fn latest_stable(api: &str) -> Result<String, String> {
    let v = get_json(&format!("{api}/repos/{REPO}/releases/latest"), "releases/latest")?;
    let tag = v.get("tag_name").and_then(Value::as_str).ok_or(tr!("release sans tag"))?;
    match parse_version(tag) {
        Some(v) if v.is_stable() => Ok(tag.trim_start_matches('v').to_string()),
        _ => Err(tr!("tag non stable : {0}", tag)),
    }
}

/// Dev : la plus haute version semver des releases publiées, pré-versions
/// comprises (`per_page` pour GitHub, `limit` pour Forgejo).
fn latest_dev(api: &str) -> Result<String, String> {
    let v = get_json(&format!("{api}/repos/{REPO}/releases?per_page=50&limit=50"), "releases")?;
    v.as_array()
        .ok_or(tr!("liste de releases attendue"))?
        .iter()
        .filter(|r| !r.get("draft").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|r| r.get("tag_name").and_then(Value::as_str))
        .filter_map(|tag| parse_version(tag).map(|v| (v, tag)))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, tag)| tag.trim_start_matches('v').to_string())
        .ok_or(tr!("aucune release"))
}

/// Dernière release du canal, forge par forge. Ok((version, forge)) ou Err.
pub fn check_latest(channel: Channel) -> Result<(String, &'static str), String> {
    let mut errors = Vec::new();
    for (name, _server, api) in FORGES {
        let result = match channel {
            Channel::Stable => latest_stable(api),
            Channel::Dev => latest_dev(api),
        };
        match result {
            Ok(version) => return Ok((version, name)),
            Err(e) => errors.push(tr!("{0} : {1}", name, e)),
        }
    }
    Err(errors.join(" ; "))
}

/// Télécharge l'exe standalone de la version, en extrait l'archive embarquée
/// et la pose dans pending-<version>/. Renvoie le dossier racine extrait
/// (celui qui contient l'exe et app/).
pub fn download(paths: &Paths, version: &str) -> Result<PathBuf, String> {
    let target = target_triple().ok_or(tr!("plateforme non couverte par la CI"))?;
    let exe_suffix = if cfg!(windows) { ".exe" } else { "" };
    let asset = format!("zra-{version}-{target}{exe_suffix}");
    let mut errors = Vec::new();
    let mut bytes: Option<Vec<u8>> = None;
    for (name, server, _api) in FORGES {
        let url = format!("{server}/{REPO}/releases/download/v{version}/{asset}");
        match agent(Duration::from_secs(300)).get(&url).call() {
            Ok(resp) => {
                let mut buf = Vec::new();
                use std::io::Read;
                if let Err(e) = resp.into_reader().take(200 * 1024 * 1024).read_to_end(&mut buf) {
                    errors.push(tr!("{0} : lecture : {1}", name, e));
                    continue;
                }
                if buf.is_empty() {
                    errors.push(tr!("{0} : fichier vide", name));
                    continue;
                }
                bytes = Some(buf);
                break;
            }
            Err(e) => errors.push(tr!("{0} : {1}", name, e)),
        }
    }
    let bytes = bytes.ok_or_else(|| errors.join(" ; "))?;

    // Archive embarquée de l'exe standalone (footer — standalone.rs).
    let (off, len) = crate::standalone::payload_range(&bytes)
        .ok_or_else(|| tr!("l'exe standalone téléchargé n'embarque pas d'archive"))?;
    let payload = &bytes[off as usize..(off + len) as usize];
    pose_pending(paths, version, payload)
}

/// Pose un zip en pending : extraction dans `.zra/updates/pending-<v>/`
/// (dossier racine conservé, exe + app/ validés), état `pending` mis à jour.
/// Utilisé par le téléchargement de l'update et par le re-run « upgrade » du
/// standalone (standalone.rs) — un seul mécanisme. Renvoie le dossier racine
/// extrait (celui qui contient l'exe et app/).
pub(crate) fn pose_pending(paths: &Paths, version: &str, zip: &[u8]) -> Result<PathBuf, String> {
    let dir = pending_dir(paths, version);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(|e| tr!("création de {0} : {1}", dir.display(), e))?;
    let zip_path = updates_dir(paths).join("embedded.zip");
    fs::write(&zip_path, zip).map_err(|e| tr!("écriture du zip : {0}", e))?;
    extract_zip(&zip_path, &dir)?;
    let _ = fs::remove_file(&zip_path);

    // L'archive contient un dossier racine nommé zra-<version>-<target>/.
    let inner = fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.is_dir())
        .ok_or(tr!("archive sans dossier racine"))?;
    let exe = inner.join(if cfg!(windows) { "zra-tray.exe" } else { "zra-tray" });
    if !exe.is_file() || !inner.join("app/zra-daemon/index.js").is_file() {
        return Err(tr!("archive incomplète (exe ou app/ manquant)"));
    }
    let mut st = UpdateState::load(paths);
    st.pending = Some(version.to_string());
    st.save(paths);
    Ok(inner)
}

/// Extraction zip (crate `zip`, deflate) — chemins sûrs : pas de traversal.
/// Restitue le mode Unix de l’entrée quand l’archive le porte (outil `zip`) :
/// sans lui, le binaire extrait perd son bit exécutable (Compress-Archive
/// n’écrit pas de modes — `ensure_exec` parvient en renfort aux points qui
/// posent le binaire).
fn extract_zip(zip_path: &Path, dest: &Path) -> Result<(), String> {
    let file = fs::File::open(zip_path).map_err(|e| tr!("ouverture du zip : {0}", e))?;
    let archive = zip::ZipArchive::new(file).map_err(|e| tr!("zip illisible : {0}", e))?;
    extract_archive(archive, dest)
}

/// Cœur d'extraction, depuis un reader quelconque (zip sur disque pour
/// l'update, archive embarquée du standalone en mémoire).
pub(crate) fn extract_archive<R: std::io::Read + std::io::Seek>(
    mut archive: zip::ZipArchive<R>,
    dest: &Path,
) -> Result<(), String> {
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| tr!("entrée {0} : {1}", i, e))?;
        let Some(rel) = entry.enclosed_name() else { continue }; // traversal : ignoré
        let out = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| tr!("{0} : {1}", out.display(), e))?;
        } else {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(|e| tr!("{0} : {1}", parent.display(), e))?;
            }
            let mut f = fs::File::create(&out).map_err(|e| tr!("{0} : {1}", out.display(), e))?;
            std::io::copy(&mut entry, &mut f).map_err(|e| tr!("{0} : {1}", out.display(), e))?;
            #[cfg(unix)]
            if let Some(mode) = entry.unix_mode() {
                use std::os::unix::fs::PermissionsExt;
                f.set_permissions(std::fs::Permissions::from_mode(mode))
                    .map_err(|e| tr!("{0} : {1}", out.display(), e))?;
            }
        }
    }
    Ok(())
}

/// Copie récursive : écrase les fichiers, crée les dossiers.
pub(crate) fn copy_rec(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        fs::create_dir_all(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_rec(&entry.path(), &dst.join(entry.file_name()))?;
        }
    } else {
        fs::copy(src, dst)?;
    }
    Ok(())
}

/// Entrées de `app/` livrées par cette version — à garder en phase avec
/// `scripts/ci-package-app.mjs`. Seules elles (et celles de la nouvelle
/// version) sont retirées à l'update : un fichier ajouté par l'utilisateur reste.
const SHIPPED: [&str; 9] = [
    "zra-daemon",
    "zra-client",
    "zra-shim",
    "zra-relay",
    "i18n",
    "scripts",
    "package.json",
    "zra.config.example.json",
    "zra.config.example.en.json",
];

/// Remplace le code de `app/` par celui du pending (montée ou descente de
/// version) : les fichiers retirés par la nouvelle version disparaissent.
/// `.zra` (verrou du tray, pendings) et `zra.config.json` ne sont jamais
/// touchés. Le service doit être arrêté avant.
/// 1. Les anciennes entrées sont renommées dans `.zra/updates/old-<ts>/`
///    (même volume, rien n'est supprimé) ; un renommage refusé (fichier
///    verrouillé sous Windows) remet tout en place et annule.
/// 2. Les nouvelles sont copiées ; un échec retire le partiel et restaure.
/// 3. L'ancien code est supprimé, au mieux (les restes partent à la suivante).
pub fn replace_app(inner: &Path, paths: &Paths) -> Result<(), String> {
    let new_app = inner.join("app");
    let mut names: Vec<std::ffi::OsString> = SHIPPED.iter().map(Into::into).collect();
    for entry in fs::read_dir(&new_app).map_err(|e| tr!("{0} : {1}", new_app.display(), e))? {
        let name = entry.map_err(|e| e.to_string())?.file_name();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.retain(|n| n != ".zra" && n != "zra.config.json");

    remove_prefixed(paths, "old-");
    let old = updates_dir(paths).join(format!("old-{}", now_secs()));
    fs::create_dir_all(&old).map_err(|e| tr!("création de {0} : {1}", old.display(), e))?;
    let restore = |moved: &[&std::ffi::OsString]| {
        for name in moved {
            let _ = fs::rename(old.join(name), paths.root.join(name));
        }
        let _ = fs::remove_dir_all(&old);
    };

    let mut moved = Vec::new();
    for name in &names {
        let current = paths.root.join(name);
        if fs::symlink_metadata(&current).is_err() {
            continue;
        }
        if let Err(e) = fs::rename(&current, old.join(name)) {
            restore(&moved);
            return Err(tr!("{0} est verrouillé, update annulée : {1}", name.to_string_lossy(), e));
        }
        moved.push(name);
    }

    for name in &names {
        let src = new_app.join(name);
        if !src.exists() {
            continue;
        }
        if let Err(e) = copy_rec(&src, &paths.root.join(name)) {
            // Tout ce qui est à la place des entrées mises de côté est neuf.
            for name in &names {
                remove_path(&paths.root.join(name));
            }
            restore(&moved);
            return Err(tr!("copie de {0}, update annulée : {1}", name.to_string_lossy(), e));
        }
    }

    let _ = fs::remove_dir_all(&old);
    Ok(())
}

fn remove_path(path: &Path) {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => drop(fs::remove_dir_all(path)),
        Ok(_) => drop(fs::remove_file(path)),
        Err(_) => {}
    }
}

/// Bit exécutable du binaire — l’extraction zip ne le restitue pas toujours
/// (archive sans modes Unix, ex. Compress-Archive) : forcé 0755 aux points qui
/// posent le binaire (install standalone, application du pending).
#[cfg(unix)]
pub(crate) fn ensure_exec(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .map_err(|e| tr!("permissions de {0} : {1}", path.display(), e))
}

/// Applique le pending puis relance le tray. Ne rend jamais la main en cas de
/// succès (exit ou exec). Le service doit déjà être arrêté.
pub fn apply_and_relaunch(paths: &Paths, inner: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let new_exe = inner.join(if cfg!(windows) { "zra-tray.exe" } else { "zra-tray" });
    #[cfg(unix)]
    ensure_exec(&new_exe)?; // le pending peut venir d’une extraction sans modes

    #[cfg(windows)]
    {
        // L'exe vivant est verrouillé en écriture/suppression, mais pas en
        // renommage : l'ancien devient .old, le neuf prend sa place, et un
        // script détaché attend notre exit pour supprimer .old et relancer.
        // L'exe d'abord : si app/ échoue ensuite, l'ancien exe revient.
        let old = exe.with_file_name("zra-tray.old.exe");
        let _ = fs::remove_file(&old);
        fs::rename(&exe, &old).map_err(|e| tr!("renommage de l'exe : {0}", e))?;
        let placed = fs::copy(&new_exe, &exe)
            .map_err(|e| tr!("copie du nouvel exe : {0}", e))
            .and_then(|_| replace_app(inner, paths));
        if let Err(e) = placed {
            let _ = fs::remove_file(&exe);
            let _ = fs::rename(&old, &exe); // marche arrière : l'ancien reprend sa place
            return Err(e);
        }
        let base = paths.root.parent().unwrap_or(&paths.root);
        // Même course que la désinstallation : le verrou de l'exe peut survivre
        // quelques millisecondes à l'exit — retry avant de relancer.
        let old_q = old.to_string_lossy().replace('\'', "''");
        let script = format!(
            "Wait-Process -Id {} -ErrorAction SilentlyContinue; for ($i = 0; $i -lt 30; $i++) {{ if (-not (Test-Path -LiteralPath '{old_q}')) {{ break }}; Remove-Item -LiteralPath '{old_q}' -Force -ErrorAction SilentlyContinue; Start-Sleep -Milliseconds 500 }}; Start-Process -FilePath '{}' -WorkingDirectory '{}'",
            std::process::id(),
            exe.to_string_lossy().replace('\'', "''"),
            base.to_string_lossy().replace('\'', "''"),
        );
        use std::os::windows::process::CommandExt;
        Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
            .current_dir(std::env::temp_dir()) // cwd neutre (cf. désinstallation)
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn()
            .map_err(|e| tr!("script de relance : {0}", e))?;
        cleanup_pending(paths);
        std::process::exit(0);
    }

    #[cfg(unix)]
    {
        // Renommer par-dessus l'exe vivant est permis (l'ancien inode reste
        // mapped) ; exec remplace le processus en place — même pid, l'unité
        // systemd --user ne voit pas d'arrêt.
        replace_app(inner, paths)?;
        fs::rename(&new_exe, &exe).map_err(|e| tr!("remplacement de l'exe : {0}", e))?;
        use std::os::unix::process::CommandExt;
        let base = paths.root.parent().unwrap_or(&paths.root).to_path_buf();
        cleanup_pending(paths);
        let err = Command::new(&exe).current_dir(base).exec();
        Err(tr!("exec : {0}", err))
    }
}

/// Retrait des dossiers pending (après application).
pub(crate) fn cleanup_pending(paths: &Paths) {
    remove_prefixed(paths, "pending-");
}

fn remove_prefixed(paths: &Paths, prefix: &str) {
    if let Ok(entries) = fs::read_dir(updates_dir(paths)) {
        for entry in entries.filter_map(Result::ok) {
            if entry.file_name().to_string_lossy().starts_with(prefix) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// Projection pour la console.
pub fn state_json(paths: &Paths, current: Option<String>) -> Value {
    let st = UpdateState::load(paths);
    json!({
        "supported": is_app_layout(paths) && target_triple().is_some(),
        "autoUpdate": st.auto_update,
        "channel": st.channel,
        "current": current,
        "pending": st.pending,
        "latest": st.latest,
        "lastCheck": st.last_check,
        "error": st.error,
    })
}

/// Vérifie + télécharge une version plus récente du canal. À appeler depuis un
/// thread ou une requête dédiée — c'est long (réseau). Renvoie la projection.
pub fn check_and_fetch(paths: &Paths, current: Option<String>) -> Value {
    fetch(paths, current, false)
}

/// Action de la console. Vers dev : vérification immédiate. Vers stable : la
/// dernière stable est téléchargée même si elle est plus ancienne que la
/// version de test installée, puis installée au prochain redémarrage.
pub fn switch_channel(paths: &Paths, channel: Channel, current: Option<String>) -> Value {
    UpdateState::set_channel(paths, channel);
    fetch(paths, current, channel == Channel::Stable)
}

fn fetch(paths: &Paths, current: Option<String>, allow_downgrade: bool) -> Value {
    let mut st = UpdateState::load(paths);
    st.last_check = Some(now_secs().to_string());
    st.error = None;
    if !is_app_layout(paths) || target_triple().is_none() {
        st.save(paths);
        return state_json(paths, current);
    }
    match check_latest(st.channel) {
        Ok((latest, _forge)) => {
            st.latest = Some(latest.clone());
            let cur = current.clone().unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
            let wanted = if allow_downgrade { latest != cur } else { newer(&latest, &cur) };
            if wanted && st.pending.as_deref() != Some(latest.as_str()) {
                match download(paths, &latest) {
                    Ok(_) => st.pending = Some(latest),
                    Err(e) => st.error = Some(e),
                }
            }
        }
        Err(e) => st.error = Some(e),
    }
    st.save(paths);
    state_json(paths, current)
}

/// Horodatage de dernière vérification (secondes epoch) — la page le formate
/// en date locale (pas de dépendance chrono côté Rust).
fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_version_semver() {
        assert!(parse_version("v0.6.1").unwrap().is_stable());
        assert!(parse_version("0.6.1").unwrap().is_stable());
        assert!(!parse_version("v1.0.0-dev.3").unwrap().is_stable());
        assert!(!parse_version("1.0.0-rc.1").unwrap().is_stable());
        assert_eq!(parse_version("1.0.0+build.5"), parse_version("1.0.0"));
        assert_eq!(parse_version("v0.6"), None);
        assert_eq!(parse_version("v0.6.1.2"), None);
        assert_eq!(parse_version("v1.0.0-"), None);
        assert_eq!(parse_version("v1.0.0-dev..1"), None);
        assert_eq!(parse_version("n'importe quoi"), None);
    }

    #[test]
    fn newer_compare_semver() {
        assert!(newer("0.6.1", "0.6.0"));
        assert!(newer("0.7.0", "0.6.9"));
        assert!(newer("1.0.0", "0.9.9"));
        assert!(!newer("0.6.0", "0.6.0"));
        assert!(!newer("0.5.4", "0.6.0"));
        // Pré-versions : dev < rc < stable, identifiants numériques comparés en nombres.
        assert!(newer("1.0.0-dev.1", "0.7.2"));
        assert!(newer("1.0.0-dev.10", "1.0.0-dev.9"));
        assert!(newer("1.0.0-rc.1", "1.0.0-dev.12"));
        assert!(newer("1.0.0", "1.0.0-rc.3"));
        assert!(!newer("0.7.3", "1.0.0-dev.1"), "pas de retour de dev vers une stable plus basse");
        assert!(newer("1.0.0-dev.1.1", "1.0.0-dev.1"), "le plus court d'abord");
        assert!(!newer("pas une version", "0.7.1"));
    }

    #[test]
    fn canal_defaut_stable_et_changement() {
        let dir = std::env::temp_dir().join(format!("zra-update-channel-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let paths = Paths { root: dir.clone(), zra: dir.join(".zra"), config_zra: dir.join(".zra"), logs: dir.join(".zra/logs") };
        // État écrit par une 0.7.1 : sans champ `channel`.
        fs::create_dir_all(updates_dir(&paths)).unwrap();
        fs::write(state_file(&paths), r#"{"autoUpdate":true,"latest":"0.7.1"}"#).unwrap();
        assert_eq!(UpdateState::load(&paths).channel, Channel::Stable);

        fs::create_dir_all(pending_dir(&paths, "0.7.3").join("zra-0.7.3-x")).unwrap();
        let mut st = UpdateState::load(&paths);
        st.pending = Some("0.7.3".into());
        st.save(&paths);
        UpdateState::set_channel(&paths, Channel::Dev);
        let st = UpdateState::load(&paths);
        assert_eq!(st.channel, Channel::Dev);
        assert!(st.pending.is_none(), "le téléchargement de l'autre canal est abandonné");
        assert!(!pending_dir(&paths, "0.7.3").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Régression 0.7.0 → 0.7.1 : l’extraction ne restituait pas les modes
    /// Unix — le binaire extrait perdait son bit exécutable (update et install
    /// standalone morts sous Linux, `exec` en EACCES).
    #[test]
    fn extraction_restitue_le_bit_executable() {
        use std::io::Write;
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;

        let buf = std::io::Cursor::new(Vec::new());
        let mut w = zip::ZipWriter::new(buf);
        let opts = zip::write::SimpleFileOptions::default();
        w.start_file("zra-0.7.1-x/zra-tray", opts.clone().unix_permissions(0o755)).unwrap();
        w.write_all(b"binaire").unwrap();
        w.start_file("zra-0.7.1-x/app/package.json", opts.unix_permissions(0o644)).unwrap();
        w.write_all(b"{}").unwrap();
        let buf = w.finish().unwrap();

        let dir = std::env::temp_dir().join(format!("zra-extract-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let archive = zip::ZipArchive::new(buf).unwrap();
        extract_archive(archive, &dir).unwrap();
        assert!(dir.join("zra-0.7.1-x/zra-tray").is_file(), "le binaire doit être extrait");

        // Les modes Unix ne sont vérifiables que sous Unix (sous Windows, la
        // constitution du zip et l’extraction restent couvertes ci-dessus).
        #[cfg(unix)]
        {
            let mode = fs::metadata(dir.join("zra-0.7.1-x/zra-tray")).unwrap().permissions().mode();
            assert!(mode & 0o111 != 0, "le binaire doit être exécutable (mode {mode:o})");
            let mode = fs::metadata(dir.join("zra-0.7.1-x/app/package.json")).unwrap().permissions().mode();
            assert!(mode & 0o111 == 0, "un fichier de données reste non exécutable (mode {mode:o})");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_app_remplace_le_code_et_preserve_les_donnees() {
        let dir = std::env::temp_dir().join(format!("zra-update-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let root = dir.join("app");
        let inner = dir.join("pending").join("zra-0.7.0-x");
        fs::create_dir_all(root.join(".zra/updates/old-1")).unwrap();
        fs::create_dir_all(root.join("zra-daemon")).unwrap();
        fs::create_dir_all(root.join("zra-relay")).unwrap();
        fs::create_dir_all(inner.join("app/zra-daemon")).unwrap();
        fs::create_dir_all(inner.join("app/.zra")).unwrap();
        fs::write(root.join(".zra/tray.json"), "données").unwrap();
        fs::write(root.join("zra.config.json"), "réglages").unwrap();
        fs::write(root.join("notes.txt"), "à l'utilisateur").unwrap();
        fs::write(root.join("zra-daemon/obsolete.js"), "ancien").unwrap();
        fs::write(root.join("zra-daemon/index.js"), "ancien").unwrap();
        fs::write(root.join("zra-relay/index.js"), "retiré par la nouvelle version").unwrap();
        fs::write(inner.join("app/zra-daemon/index.js"), "neuf").unwrap();
        fs::write(inner.join("app/package.json"), "{}").unwrap();
        fs::write(inner.join("app/nouveau.json"), "{}").unwrap();
        fs::write(inner.join("app/.zra/tray.json"), "écraserait").unwrap();
        fs::write(inner.join("app/zra.config.json"), "écraserait").unwrap();

        let paths = Paths { root: root.clone(), zra: root.join(".zra"), config_zra: root.join(".zra"), logs: root.join(".zra/logs") };
        replace_app(&inner, &paths).unwrap();
        assert_eq!(fs::read_to_string(root.join(".zra/tray.json")).unwrap(), "données");
        assert_eq!(fs::read_to_string(root.join("zra.config.json")).unwrap(), "réglages");
        assert_eq!(fs::read_to_string(root.join("notes.txt")).unwrap(), "à l'utilisateur");
        assert_eq!(fs::read_to_string(root.join("zra-daemon/index.js")).unwrap(), "neuf");
        assert!(!root.join("zra-daemon/obsolete.js").exists(), "fichier retiré par la nouvelle version");
        assert!(!root.join("zra-relay").exists(), "dossier livré absent de la nouvelle version");
        assert!(root.join("package.json").is_file());
        assert!(root.join("nouveau.json").is_file());
        let restes: Vec<_> = fs::read_dir(root.join(".zra/updates")).unwrap().collect();
        assert!(restes.is_empty(), "l'ancien code et les restes old-* sont supprimés");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Un renommage refusé laisse l'installation intacte.
    #[cfg(windows)]
    #[test]
    fn replace_app_annule_si_un_fichier_est_verrouille() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("zra-update-lock-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let root = dir.join("app");
        let inner = dir.join("pending").join("zra-0.7.0-x");
        fs::create_dir_all(root.join(".zra")).unwrap();
        fs::create_dir_all(root.join("zra-daemon")).unwrap();
        fs::create_dir_all(inner.join("app/zra-daemon")).unwrap();
        fs::write(root.join("package.json"), "ancien").unwrap();
        fs::write(root.join("zra-daemon/index.js"), "ancien").unwrap();
        fs::write(inner.join("app/package.json"), "neuf").unwrap();
        fs::write(inner.join("app/zra-daemon/index.js"), "neuf").unwrap();
        // Dernière entrée de SHIPPED : les précédentes sont déjà déplacées
        // quand le renommage est refusé (ouvert sans FILE_SHARE_DELETE).
        fs::write(root.join("zra.config.example.en.json"), "ancien").unwrap();
        let lock = fs::OpenOptions::new().read(true).share_mode(1).open(root.join("zra.config.example.en.json")).unwrap();

        let paths = Paths { root: root.clone(), zra: root.join(".zra"), config_zra: root.join(".zra"), logs: root.join(".zra/logs") };
        assert!(replace_app(&inner, &paths).is_err());
        drop(lock);
        assert_eq!(fs::read_to_string(root.join("package.json")).unwrap(), "ancien");
        assert_eq!(fs::read_to_string(root.join("zra-daemon/index.js")).unwrap(), "ancien");
        assert_eq!(fs::read_dir(root.join(".zra/updates")).unwrap().count(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn zip_roundtrip_layout_archive() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("zra-update-zip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("zra-0.7.0-x.zip");
        let file = fs::File::create(&zip_path).unwrap();
        let mut zw = zip::ZipWriter::new(file);
        let opts: zip::write::FileOptions<'_, ()> = zip::write::FileOptions::default();
        // Le zip de la CI contient un dossier racine nommé.
        zw.add_directory("zra-0.7.0-x/", opts).unwrap();
        zw.add_directory("zra-0.7.0-x/app/", opts).unwrap();
        zw.start_file("zra-0.7.0-x/zra-tray.exe", opts).unwrap();
        zw.write_all(b"exe").unwrap();
        zw.start_file("zra-0.7.0-x/app/zra-daemon/index.js", opts).unwrap();
        zw.write_all(b"daemon").unwrap();
        // Traversal : doit être ignoré, pas extrait hors de dest.
        zw.start_file("../evil.txt", opts).unwrap();
        zw.write_all(b"non").unwrap();
        zw.finish().unwrap();

        let dest = dir.join("out");
        fs::create_dir_all(&dest).unwrap();
        extract_zip(&zip_path, &dest).unwrap();
        assert!(dest.join("zra-0.7.0-x/zra-tray.exe").is_file());
        assert_eq!(fs::read_to_string(dest.join("zra-0.7.0-x/app/zra-daemon/index.js")).unwrap(), "daemon");
        assert!(!dir.join("evil.txt").exists(), "traversal ignoré");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn etat_defaut_auto_active() {
        let dir = std::env::temp_dir().join(format!("zra-update-state-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let paths = Paths { root: dir.clone(), zra: dir.join(".zra"), config_zra: dir.join(".zra"), logs: dir.join(".zra/logs") };
        let st = UpdateState::load(&paths);
        assert!(st.auto_update, "défaut activé (conception)");
        assert!(st.pending.is_none());
        st.save(&paths);
        assert!(UpdateState::load(&paths).auto_update);
        fs::remove_dir_all(&dir).unwrap();
    }
}