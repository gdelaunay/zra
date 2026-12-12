//! Cœur du client ZRA, sans GPUI ni navigateur. Le protocole est celui de
//! `docs/fr/protocol.md` ; le reste est le port de `zra-client/js`
//! (`link.js`, `store.js`, `acp.js`, `settings.js`, `i18n.js`).
//!
//! Tout ce qui touche la plateforme (horloge, hasard, stockage, sockets) passe
//! par [`Platform`] et par les opérations que le store dépose dans `ops`
//! ([`link::SocketOp`]) : le navigateur aujourd'hui, Android demain.

pub mod i18n;
pub mod link;
pub mod mentions;
pub mod protocol;
pub mod settings;
pub mod store;
pub mod timeline;

/// Services de la plateforme dont le cœur a besoin.
pub trait Platform {
    /// Maintenant, en ms depuis l'epoch.
    fn now_ms(&self) -> u64;
    /// Maintenant, en ISO 8601 (dates des événements reçus sans `at`).
    fn now_iso(&self) -> String;
    /// Nombre pseudo-aléatoire dans [0, 1).
    fn random(&self) -> f64;
    fn storage_get(&self, key: &str) -> Option<String>;
    /// En cas d'échec (mode privé, quota), l'état reste en mémoire ; la
    /// plateforme journalise l'erreur.
    fn storage_set(&self, key: &str, value: &str);
    /// `navigator.userAgent`, pour nommer l'appareil à l'appairage.
    fn user_agent(&self) -> String;
}

#[cfg(test)]
pub(crate) mod testing {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    use super::Platform;

    /// Plateforme des tests : horloge pilotée à la main, stockage en mémoire.
    #[derive(Default)]
    pub struct FakePlatform {
        pub now: Cell<u64>,
        pub storage: RefCell<HashMap<String, String>>,
    }

    impl FakePlatform {
        pub fn advance(&self, ms: u64) {
            self.now.set(self.now.get() + ms);
        }
    }

    impl Platform for FakePlatform {
        fn now_ms(&self) -> u64 {
            self.now.get()
        }
        fn now_iso(&self) -> String {
            format!("t{}", self.now.get())
        }
        fn random(&self) -> f64 {
            0.0
        }
        fn storage_get(&self, key: &str) -> Option<String> {
            self.storage.borrow().get(key).cloned()
        }
        fn storage_set(&self, key: &str, value: &str) {
            self.storage.borrow_mut().insert(key.into(), value.into());
        }
        fn user_agent(&self) -> String {
            "Mozilla/5.0 (Linux; Android 14) Chrome/130.0".into()
        }
    }
}
