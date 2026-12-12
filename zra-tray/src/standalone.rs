// Exe standalone (Distribution) : le seul fichier distribué au grand public —
// le binaire tray avec l'archive « app » embarquée à sa suite
// (format : [exe][zip][taille du zip u64 LE][magie ZRASTB01]). Le même
// binaire sert de stub : sans footer (dev, copie installée), comportement
// inchangé ; avec footer, il joue l'installateur — pas de mode portable :
// la config vit dans le dossier utilisateur et l'exe nu ne trouverait pas
// `app/`, donc l'installation est la seule vie possible, faite par lui :
//
// 1. instance déjà installée → la lancer telle quelle (l'exe téléchargé
//    n'est qu'un point d'entrée — **sauf s'il est plus récent** : la version
//    embarquée est alors posée en pending et appliquée à l'arrêt du tray,
//    ou tout de suite si aucune instance ne vit ; même mécanique que
//    l'update 5.4) ;
// 2. sinon → extraire l'archive directement à l'emplacement d'installation
//    (`install.rs::target`, racine du zip ignorée), poser raccourci et clé
//    d'applications à l'onboarding qui suit, puis lancer la copie.
//
// Plus de cache, plus de deux vies : un emplacement fixe, une config au
// dossier utilisateur, la désinstallation par la console qui seule supprime
// le dossier.

use std::fs::{self};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::i18n::tr;

const MAGIC: [u8; 8] = *b"ZRASTB01";
/// Footer : 8 octets de taille (u64 LE) + 8 octets de magie, en fin de fichier.
const FOOTER_LEN: u64 = 16;

/// Zone du zip embarqué dans des octets déjà lus — None si pas de footer.
/// Partagé avec l'update (l'exe standalone téléchargé y relit son archive).
pub fn payload_range(bytes: &[u8]) -> Option<(u64, u64)> {
    let n = bytes.len() as u64;
    if n < FOOTER_LEN {
        return None;
    }
    let b = &bytes[bytes.len() - FOOTER_LEN as usize..];
    if b[8..] != MAGIC {
        return None;
    }
    let zip_len = u64::from_le_bytes(b[..8].try_into().unwrap());
    let end = zip_len.checked_add(FOOTER_LEN);
    if zip_len == 0 || end.is_none_or(|end| n < end) {
        return None;
    }
    Some((n - zip_len - FOOTER_LEN, zip_len))
}

/// Zone du zip embarqué d'un fichier — None si pas de footer. Ne lit que la
/// fin : un lancement normal (exe nu) ne paie jamais la lecture du payload.
fn footer_at(path: &Path) -> Result<Option<(u64, u64)>, String> {
    let mut f = fs::File::open(path).map_err(|e| tr!("lecture de {0} : {1}", path.display(), e))?;
    let len = f.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    if len < FOOTER_LEN {
        return Ok(None);
    }
    f.seek(SeekFrom::Start(len - FOOTER_LEN)).map_err(|e| e.to_string())?;
    let mut footer = [0u8; 16];
    f.read_exact(&mut footer).map_err(|e| e.to_string())?;
    if footer[8..] != MAGIC {
        return Ok(None);
    }
    let zip_len = u64::from_le_bytes(footer[..8].try_into().unwrap());
    let end = zip_len.checked_add(FOOTER_LEN);
    if zip_len == 0 || end.is_none_or(|end| len < end) {
        return Ok(None);
    }
    Ok(Some((len - zip_len - FOOTER_LEN, zip_len)))
}

fn read_payload_at(path: &Path, (off, len): (u64, u64)) -> Result<Vec<u8>, String> {
    let mut f = fs::File::open(path).map_err(|e| tr!("lecture de {0} : {1}", path.display(), e))?;
    f.seek(SeekFrom::Start(off)).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; len as usize];
    f.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

/// Stub : si l'exe porte une archive embarquée, jouer l'installateur — ne rend
/// jamais la main dans ce cas (exit). Exe nu : retour immédiat, le tray suit
/// son cours normal.
pub fn bootstrap() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Ok(Some(range)) = footer_at(&exe) else { return };
    let payload = match read_payload_at(&exe, range) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(1);
        }
    };
    let target = match crate::install::target() {
        Some(t) => t,
        None => {
            eprintln!("{}", tr!("emplacement d'installation introuvable (LOCALAPPDATA/HOME)"));
            std::process::exit(1);
        }
    };
    // Déjà installé : la copie installée prime — ou re-run « upgrade » si
    // l'archive embarquée est plus récente.
    if complete_at(&target) {
        eprintln!("{}", tr!("[zra-tray] instance installée détectée ({0}) — lancement de celle-ci.", target.display()));
        maybe_upgrade(&payload, &target);
        launch_installed(&target);
    }
    if let Err(e) = install_payload(&payload, &target) {
        eprintln!("{}", e);
        std::process::exit(1);
    }
    launch_installed(&target);
}

/// Re-run « upgrade » : l'archive embarquée est-elle plus récente que la
/// version installée (comparaison semver, pré-versions comprises : lancer un
/// exe dev est un choix explicite) ? Si oui, la poser.
fn maybe_upgrade(payload: &[u8], target: &Path) {
    let Some(root) = archive_root(payload) else { return };
    let Some(version) = embedded_version(&root, crate::update::target_triple()) else { return };
    let Some(installed) = installed_version(target) else { return };
    if crate::update::newer(&version, &installed) {
        upgrade_installed(payload, target, &version);
    }
}

/// Dossier racine de l'archive embarquée (`zra-<version>-<cible>/`).
fn archive_root(payload: &[u8]) -> Option<String> {
    let reader = std::io::Cursor::new(payload);
    let archive = zip::ZipArchive::new(reader).ok()?;
    root_folder(&archive)
}

/// Version de l'archive embarquée, lue sur son dossier racine
/// `zra-<version>-<cible>/`. La cible doit être la nôtre (sinon l'exe est
/// téléchargé pour une autre plateforme) et la version du semver valide,
/// pré-versions comprises (`update.rs::parse_version`).
fn embedded_version(root: &str, triple: Option<&str>) -> Option<String> {
    let rest = root.strip_prefix("zra-")?;
    let triple = triple?;
    let v = rest.strip_suffix(&format!("-{triple}"))?;
    (crate::update::parse_version(v).is_some()).then(|| v.to_string())
}

/// Version installée (`app/package.json`, lu aussi par la console).
fn installed_version(target: &Path) -> Option<String> {
    let text = fs::read_to_string(target.join("app").join("package.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v.get("version")?.as_str().map(str::to_string)
}

/// Applique la mise à jour d'un re-run : posée en pending (même mécanique
/// que l'update 5.4, `pose_pending`), puis :
/// - instance vivante (verrou tenu) → appliquée à son arrêt ou depuis la
///   console, on lance l'installée telle quelle ;
/// - aucune instance → appliquée tout de suite, verrou tenu pendant
///   l'opération : exe puis `app/` (`replace_app`), l'ancien exe revenant si
///   `app/` échoue. Un échec laisse le pending :
///   la console le montre, un re-run le retente.
fn upgrade_installed(payload: &[u8], target: &Path, version: &str) {
    let paths = crate::config::Paths::from_root(target.join("app"));
    let Ok(inner) = crate::update::pose_pending(&paths, version, payload) else { return };
    let lock_file = target.join("app").join(".zra").join("tray.lock");
    let _ = fs::create_dir_all(lock_file.parent().expect("parent du verrou"));
    let Ok(file) = fs::File::create(&lock_file) else { return };
    let mut lock = fd_lock::RwLock::new(file);
    let guard = lock.try_write();
    if guard.is_err() {
        eprintln!("{}", tr!("[zra-tray] version {0} prête — appliquée au prochain arrêt ou depuis la console de gestion.", version));
        return;
    }
    let _guard = guard.expect("verrou tenu pendant l'application");
    // Aucune instance vivante : application immédiate (le daemon meurt avec
    // le tray ; un daemon lancé à la main serait un flux contributeur, hors
    // emplacement installé).
    // Exe et app/ vont ensemble : l'ancien exe est gardé de côté jusqu'au
    // succès de replace_app, et revient sinon.
    let exe_name = if cfg!(windows) { "zra-tray.exe" } else { "zra-tray" };
    let exe = target.join(exe_name);
    let old_exe = target.join(format!("{exe_name}.old"));
    let _ = fs::remove_file(&old_exe);
    if fs::rename(&exe, &old_exe).is_err() {
        return;
    }
    let placed = fs::copy(inner.join(exe_name), &exe).is_ok() && crate::update::replace_app(&inner, &paths).is_ok();
    if !placed {
        let _ = fs::remove_file(&exe);
        let _ = fs::rename(&old_exe, &exe);
        return;
    }
    let _ = fs::remove_file(&old_exe);
    #[cfg(unix)]
    let _ = crate::update::ensure_exec(&exe); // extraction sans modes
    let mut st = crate::update::UpdateState::load(&paths);
    st.pending = None;
    st.save(&paths);
    crate::update::cleanup_pending(&paths);
}

/// Lancer la copie installée et sortir — même règle que l'ancien
/// self-install : le verrou single-instance appartient à la copie, le stub
/// ne prend jamais rien. Les arguments passent (`--headless` homelab).
fn launch_installed(target: &Path) -> ! {
    let exe = target.join(if cfg!(windows) { "zra-tray.exe" } else { "zra-tray" });
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut cmd = std::process::Command::new(&exe);
    cmd.current_dir(target).args(&args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    match cmd.spawn() {
        Ok(_) => std::process::exit(0),
        Err(e) => {
            eprintln!("{}", tr!("relance depuis {0} : {1}", target.display(), e));
            std::process::exit(1);
        }
    }
}

/// La copie à `dir` est-elle complète (exe + app/) ?
fn complete_at(dir: &Path) -> bool {
    let exe = dir.join(if cfg!(windows) { "zra-tray.exe" } else { "zra-tray" });
    exe.is_file() && dir.join("app").join("zra-daemon").join("index.js").is_file()
}

/// Extrait l'archive embarquée directement à l'emplacement d'installation
/// (racine du zip `zra-<version>-<cible>/` ignorée). Extraction dans un
/// dossier temporaire voisin puis renommage — deux lancements concurrents :
/// le perdant voit la cible complète et passe.
fn install_payload(payload: &[u8], target: &Path) -> Result<(), String> {
    let reader = std::io::Cursor::new(payload);
    let mut archive =
        zip::ZipArchive::new(reader).map_err(|e| tr!("archive embarquée illisible : {0}", e))?;
    let root = root_folder(&archive).ok_or_else(|| tr!("archive embarquée sans dossier racine"))?;
    let parent = target.parent().ok_or_else(|| tr!("emplacement d'installation introuvable (LOCALAPPDATA/HOME)"))?;
    let _ = fs::create_dir_all(parent);
    let tmp = parent.join(format!(".zra-setup-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).map_err(|e| tr!("création de {0} : {1}", tmp.display(), e))?;
    let res = extract_root_stripped(&mut archive, &root, &tmp).and_then(|_| {
        // Restes d’une installation avortée : repartir de l’archive.
        let _ = fs::remove_dir_all(target);
        match fs::rename(&tmp, target) {
            Ok(()) => Ok(()),
            // Un autre lancement a gagné la course : sa copie est complète.
            Err(_) if complete_at(target) => Ok(()),
            Err(e) => Err(tr!("renommage vers {0} : {1}", target.display(), e)),
        }
    })
    .and_then(|_| {
        // L’extraction peut avoir perdu le bit exécutable (archive sans modes
        // Unix) : la copie installée doit être lançable.
        #[cfg(unix)]
        crate::update::ensure_exec(&target.join("zra-tray"))?;
        Ok(())
    });
    let _ = fs::remove_dir_all(&tmp);
    res
}

/// Dossier racine unique du zip (`zra-<version>-<cible>/`), None sinon.
/// Séparateur `/` ou `\\` : Compress-Archive (PowerShell 5) écrit des
/// backslashes, l'outil `zip` des slashs — les deux font partie du format.
fn root_folder<R: Read + Seek>(archive: &zip::ZipArchive<R>) -> Option<String> {
    let mut root: Option<String> = None;
    for name in archive.file_names() {
        let (first, _) = name.split_once(['/', '\\'])?;
        if first.is_empty() {
            return None;
        }
        match &root {
            Some(r) if r == first => {}
            Some(_) => return None, // deux racines : ce n'est pas notre archive
            None => root = Some(first.to_string()),
        }
    }
    root
}

/// Extraction en ignorant la racine du zip — chemins sûrs : pas de
/// traversal, composants vides et `..` ignorés, séparateurs `/` et `\\`.
fn extract_root_stripped<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    root: &str,
    dest: &Path,
) -> Result<(), String> {
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| tr!("entrée {0} : {1}", i, e))?;
        let name = entry.name().to_string();
        let mut parts: Vec<&str> = name.split(['/', '\\']).collect();
        if !parts.first().is_some_and(|p| *p == root) {
            return Err(tr!("archive embarquée sans dossier racine"));
        }
        parts.remove(0); // la racine est ignorée : la cible EST l'emplacement
        while parts.last() == Some(&"") {
            parts.pop(); // fin de chemin d'une entrée de dossier
        }
        if parts.iter().any(|p| *p == ".." || p.is_empty()) {
            continue; // traversal : ignoré
        }
        if parts.is_empty() {
            continue; // l'entrée du dossier racine
        }
        let out = dest.join(parts.iter().collect::<PathBuf>());
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| tr!("{0} : {1}", out.display(), e))?;
        } else {
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(|e| tr!("{0} : {1}", parent.display(), e))?;
            }
            let mut f = fs::File::create(&out).map_err(|e| tr!("{0} : {1}", out.display(), e))?;
            std::io::copy(&mut entry, &mut f).map_err(|e| tr!("{0} : {1}", out.display(), e))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tmp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zra-standalone-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Assemble un standalone comme le fait la CI (ci-package-app.mjs) :
    /// le format est le contrat entre les deux côtés.
    fn build_standalone(path: &Path, exe: &[u8], zip: &[u8]) {
        let mut f = fs::File::create(path).unwrap();
        f.write_all(exe).unwrap();
        f.write_all(zip).unwrap();
        f.write_all(&(zip.len() as u64).to_le_bytes()).unwrap();
        f.write_all(&MAGIC).unwrap();
    }

    /// Zip avec dossier racine nommé, comme l'archive de la CI.
    fn zip_bytes(root: &str, sep: char) -> Vec<u8> {
        let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts: zip::write::FileOptions<'_, ()> = zip::write::FileOptions::default();
        let tray = if cfg!(windows) { "zra-tray.exe" } else { "zra-tray" };
        zw.start_file(format!("{root}{sep}{tray}"), opts).unwrap();
        zw.write_all(b"exe").unwrap();
        zw.start_file(format!("{root}{sep}app{sep}zra-daemon{sep}index.js"), opts).unwrap();
        zw.write_all(b"daemon").unwrap();
        // Traversal : doit être ignoré, pas extrait hors de dest.
        zw.start_file(format!("{root}{sep}..{sep}evil.txt"), opts).unwrap();
        zw.write_all(b"non").unwrap();
        zw.finish().unwrap().into_inner()
    }

    #[test]
    fn footer_avec_sans_payload() {
        let dir = tmp("footer");
        let zip = zip_bytes("zra-1.0.0-x", '/');
        let file = dir.join("standalone.exe");
        build_standalone(&file, b"MZEXE", &zip);
        let exe = b"plain exe sans footer, plus de 16 octets !!!!".to_vec();
        let nu = dir.join("nu.exe");
        fs::write(&nu, &exe).unwrap();

        let Some((off, len)) = footer_at(&file).unwrap() else { panic!("footer attendu") };
        assert_eq!(&read_payload_at(&file, (off, len)).unwrap()[..], &zip[..]);
        assert!(footer_at(&nu).unwrap().is_none(), "exe nu : pas de footer");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn footer_corrompu_rejete() {
        let dir = tmp("footer-corr");
        // Archive corrompue (footer intact) : c'est l'extraction qui refuse.
        let mut zip = zip_bytes("zra-1.0.0-x", '/');
        zip[3] ^= 0xff;
        let file = dir.join("standalone.exe");
        build_standalone(&file, b"exe", &zip);
        // Taille déclarée aberrante dans le footer : pas un standalone.
        let mut faux = fs::read(&file).unwrap();
        let n = faux.len();
        faux[n - 16..n - 8].copy_from_slice(&u64::MAX.to_le_bytes());
        let faux_path = dir.join("faux.exe");
        fs::write(&faux_path, &faux).unwrap();

        let Some((off, len)) = footer_at(&file).unwrap() else { panic!("footer attendu") };
        let payload = read_payload_at(&file, (off, len)).unwrap();
        assert!(install_payload(&payload, &dir.join("cible")).is_err(), "archive corrompue refusée");
        assert!(footer_at(&faux_path).unwrap().is_none(), "taille incohérente rejetée");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn installation_extraite_racine_ignoree() {
        let dir = tmp("install");
        let target = dir.join("cible");
        let payload = zip_bytes("zra-1.0.0-x", '/');
        install_payload(&payload, &target).unwrap();
        assert!(complete_at(&target), "exe + app/ en place, racine ignorée");
        assert_eq!(fs::read_to_string(target.join("app/zra-daemon/index.js")).unwrap(), "daemon");

        // Deuxième lancement concurrent gagnant : cible complète → Ok sans refaire.
        install_payload(&payload, &target).unwrap();
        // Restes avortés : l'extraction les remplace.
        fs::write(target.join("app/zra-daemon/index.js"), "amputé").unwrap();
        fs::remove_file(target.join(if cfg!(windows) { "zra-tray.exe" } else { "zra-tray" })).unwrap();
        install_payload(&payload, &target).unwrap();
        assert!(complete_at(&target));
        assert!(!dir.join("evil.txt").exists(), "traversal ignoré");
        assert!(!dir.join(".zra-setup-0").exists(), "pas de reste temporaire");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn installation_backslashes_compress_archive() {
        // Compress-Archive (PowerShell 5) : backslashes, aucun dossier racine.
        let dir = tmp("backslash");
        let target = dir.join("cible");
        let payload = zip_bytes("zra-1.0.0-x", '\\');
        install_payload(&payload, &target).unwrap();
        assert!(complete_at(&target), "séparateurs Windows acceptés");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn archive_sans_racine_refusee() {
        let dir = tmp("noroot");
        let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts: zip::write::FileOptions<'_, ()> = zip::write::FileOptions::default();
        zw.start_file("a.txt", opts).unwrap();
        zw.write_all(b"a").unwrap();
        let zip = zw.finish().unwrap().into_inner();
        assert!(install_payload(&zip, &dir.join("cible")).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn version_embarquee_lue_sur_la_racine() {
        let lx = Some("x86_64-unknown-linux-gnu");
        assert_eq!(embedded_version("zra-0.7.1-x86_64-unknown-linux-gnu", lx).as_deref(), Some("0.7.1"));
        // Pré-version : lue aussi (le tiret du suffixe ne gêne pas la cible).
        assert_eq!(
            embedded_version("zra-1.0.0-dev.3-x86_64-unknown-linux-gnu", lx).as_deref(),
            Some("1.0.0-dev.3")
        );
        // Autre plateforme, préfixe absent : pas une version lisible.
        assert_eq!(embedded_version("zra-0.7.1-x86_64-pc-windows-msvc", lx), None);
        assert_eq!(embedded_version("0.7.1-x86_64-unknown-linux-gnu", lx), None);
        assert_eq!(embedded_version("zra-0.7.1-x86_64-unknown-linux-gnu", None), None);
    }

    /// Une installation cible jouable : exe + app/ avec package.json versionné.
    fn fake_install(target: &Path, version: &str) {
        let exe_name = if cfg!(windows) { "zra-tray.exe" } else { "zra-tray" };
        fs::create_dir_all(target.join("app/zra-daemon")).unwrap();
        fs::write(target.join(exe_name), "vieux").unwrap();
        fs::write(target.join("app/zra-daemon/index.js"), "vieux").unwrap();
        fs::write(target.join("app/package.json"), format!("{{\"version\":\"{version}\"}}")).unwrap();
    }

    /// Archive zip (dossier racine conservé) : le contenu d'une future version.
    fn zip_app(root: &str, contenu: &str) -> Vec<u8> {
        let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts: zip::write::FileOptions<'_, ()> = zip::write::FileOptions::default();
        let sep = '/';
        zw.start_file(format!("{root}{sep}app{sep}zra-daemon{sep}index.js"), opts).unwrap();
        zw.write_all(contenu.as_bytes()).unwrap();
        zw.start_file(format!("{root}{sep}app{sep}package.json"), opts).unwrap();
        zw.write_all(b"{\"version\":\"0.7.1\"}").unwrap();
        let exe_name = if cfg!(windows) { "zra-tray.exe" } else { "zra-tray" };
        zw.start_file(format!("{root}{sep}{exe_name}"), opts).unwrap();
        zw.write_all(b"neuf").unwrap();
        zw.finish().unwrap().into_inner()
    }

    #[test]
    fn rerun_upgrade_applique_sans_instance_vivante() {
        let dir = tmp("upgrade");
        let target = dir.join("cible");
        fake_install(&target, "0.7.0");
        let payload = zip_app("zra-0.7.1-x", "neuf");

        upgrade_installed(&payload, &target, "0.7.1");

        // App mergée, exe remplacé, pending consommé.
        assert_eq!(fs::read_to_string(target.join("app/zra-daemon/index.js")).unwrap(), "neuf");
        assert_eq!(installed_version(&target).as_deref(), Some("0.7.1"));
        let exe_name = if cfg!(windows) { "zra-tray.exe" } else { "zra-tray" };
        assert_eq!(fs::read_to_string(target.join(exe_name)).unwrap(), "neuf");
        assert!(!target.join("app/.zra/updates/pending-0.7.1").exists(), "pending consommé");
        let st: crate::update::UpdateState =
            serde_json::from_str(&fs::read_to_string(target.join("app/.zra/updates/state.json")).unwrap()).unwrap();
        assert!(st.pending.is_none(), "état sans pending");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rerun_upgrade_attend_une_instance_vivante() {
        let dir = tmp("upgrade-vivant");
        let target = dir.join("cible");
        fake_install(&target, "0.7.0");
        let payload = zip_app("zra-0.7.1-x", "neuf");

        // Instance vivante simulée : le verrou est tenu par un autre handle.
        let lock_file = target.join("app/.zra/tray.lock");
        fs::create_dir_all(lock_file.parent().unwrap()).unwrap();
        let holder = fs::File::create(&lock_file).unwrap();
        let mut held = fd_lock::RwLock::new(holder);
        let held_guard = held.try_write();

        upgrade_installed(&payload, &target, "0.7.1");

        // L'app n'est PAS touchée : le pending attend l'arrêt du tray.
        assert_eq!(fs::read_to_string(target.join("app/zra-daemon/index.js")).unwrap(), "vieux");
        assert!(target.join("app/.zra/updates/pending-0.7.1").is_dir(), "pending posé");
        let st: crate::update::UpdateState =
            serde_json::from_str(&fs::read_to_string(target.join("app/.zra/updates/state.json")).unwrap()).unwrap();
        assert_eq!(st.pending.as_deref(), Some("0.7.1"));
        drop(held_guard);
        fs::remove_dir_all(&dir).unwrap();
    }
}
