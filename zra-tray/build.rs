// Icône de fichier de l'exe Windows (Explorateur, raccourci Menu Démarrer) :
// ressource Win32 embarquée à la compilation — distincte de l'icône tray
// posée au runtime par tray-icon. L'ICO est généré par scripts/gen-icons.mjs
// (aucun outil tiers, entrées PNG).
//
// Builds natifs uniquement (CI) : cfg(target_os) dans un build script parle de
// l'hôte, d'où la double garde — le bloc ne compile que sur un hôte Windows
// (winresource est une build-dependency cfg(windows)) et ne s'exécute que
// pour une cible Windows.
fn main() {
    #[cfg(target_os = "windows")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=zra-tray.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("zra-tray.ico");
        res.compile().unwrap();
    }
}
