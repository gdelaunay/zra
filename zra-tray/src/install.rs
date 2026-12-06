// Emplacement d'installation et intégration OS (raccourci Menu Démarrer,
// clé « Applications installées »). L'installation elle-même est faite par le
// stub standalone (standalone.rs : extraction directe à l'emplacement fixe) —
// plus de copie ni de mode portable : la config vit dans le dossier
// utilisateur, l'exe téléchargé n'est qu'un point d'entrée. Le recâblage des
// chemins absolus n'existe plus : l'orchestration de l'onboarding tourne
// depuis la cible dès le départ.
//
// - Emplacement : %LOCALAPPDATA%\Programs\zra (Windows, convention VS Code,
//   sans élévation) ; ~/.local/share/zra (Linux).
// - Pas de retour arrière : la sortie est la désinstallation (5.5).

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::orchestrate::Step;
use crate::i18n::tr;

/// Emplacement cible de l'installation (sans élévation).
pub fn target() -> Option<PathBuf> {
    if cfg!(windows) {
        let local = std::env::var("LOCALAPPDATA").ok()?;
        Some(PathBuf::from(local).join("Programs").join("zra"))
    } else {
        let home = std::env::var("HOME").ok()?;
        Some(PathBuf::from(home).join(".local").join("share").join("zra"))
    }
}

/// Le tray tourne-t-il depuis l'emplacement installé ?
pub fn is_installed() -> bool {
    let (Ok(exe), Some(target)) = (std::env::current_exe(), target()) else { return false };
    let exe = exe.to_string_lossy().to_lowercase();
    let target = target.to_string_lossy().to_lowercase();
    exe.starts_with(&target)
}

/// Raccourci Menu Démarrer + clé HKCU « Applications installées » (Windows),
/// posés à l'onboarding. Linux : rien ici — le backend service pose le
/// .desktop / l'unité.
#[cfg(windows)]
pub fn shortcuts(target: &Path, version: Option<String>) -> Vec<Step> {
    let mut steps = Vec::new();
    let exe = target.join("zra-tray.exe");

    // Raccourci : WScript.Shell en PowerShell (pas de crate COM).
    let start_menu = std::env::var("APPDATA").ok().map(|a| {
        PathBuf::from(a).join("Microsoft").join("Windows").join("Start Menu").join("Programs").join("ZRA.lnk")
    });
    if let Some(lnk) = start_menu {
        let script = format!(
            "$ws = New-Object -ComObject WScript.Shell; $sc = $ws.CreateShortcut('{}'); $sc.TargetPath = '{}'; $sc.WorkingDirectory = '{}'; $sc.Save()",
            lnk.to_string_lossy().replace('\'', "''"),
            exe.to_string_lossy().replace('\'', "''"),
            target.to_string_lossy().replace('\'', "''"),
        );
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let out = cmd.output();
        let (ok, output) = match out {
            Ok(o) if o.status.success() => (true, tr!("Raccourci : {0}", lnk.display())),
            Ok(o) => (false, String::from_utf8_lossy(&o.stderr).trim().to_string()),
            Err(e) => (false, tr!("PowerShell impossible : {0}", e)),
        };
        steps.push(Step { label: tr!("Raccourci Menu Démarrer"), ok, output });
    }

    // Clé HKCU (sans élévation) — retirée à la désinstallation (5.5).
    let key = crate::uninstall::UNINSTALL_KEY;
    let values: Vec<(&str, String)> = vec![
        ("DisplayName", "ZRA".into()),
        ("DisplayVersion", version.unwrap_or_else(|| env!("CARGO_PKG_VERSION").into())),
        ("Publisher", "ZRA".into()),
        ("InstallLocation", target.to_string_lossy().to_string()),
        ("UninstallString", format!("\"{}\"", exe.to_string_lossy())),
    ];
    let mut reg_ok = true;
    let mut reg_out = String::new();
    for (name, value) in values {
        let mut cmd = Command::new("reg.exe");
        cmd.args(["add", key, "/v", name, "/t", "REG_SZ", "/d", &value, "/f"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let out = cmd.output();
        match out {
            Ok(o) if o.status.success() => {}
            Ok(o) => {
                reg_ok = false;
                reg_out = String::from_utf8_lossy(&o.stderr).trim().to_string();
                break;
            }
            Err(e) => {
                reg_ok = false;
                reg_out = tr!("reg.exe impossible : {0}", e);
                break;
            }
        }
    }
    steps.push(Step {
        label: tr!("Applications installées (registre)"),
        ok: reg_ok,
        output: if reg_ok { tr!("Clé ZRA posée (HKCU).") } else { reg_out },
    });
    steps
}

#[cfg(not(windows))]
pub fn shortcuts(_target: &Path, _version: Option<String>) -> Vec<Step> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_suit_les_variables_denvironnement() {
        let _g = crate::testutil::env_guard();
        if cfg!(windows) {
            std::env::set_var("LOCALAPPDATA", "C:/fake-local");
            assert_eq!(target().unwrap(), PathBuf::from("C:/fake-local/Programs/zra"));
        } else {
            std::env::set_var("HOME", "/fake-home");
            assert_eq!(target().unwrap(), PathBuf::from("/fake-home/.local/share/zra"));
        }
    }
}
