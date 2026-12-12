//! Client mobile de ZRA, en GPUI (wasm dans le navigateur, natif Android plus
//! tard). Plan : `PLAN-GPUI.md` à la racine du dépôt. La logique (protocole,
//! connexion, état) est dans `zra_core` ; ici, la plateforme et les vues.

#[cfg(target_family = "wasm")]
mod store;
#[cfg(target_family = "wasm")]
mod web;

use std::borrow::Cow;

use gpui::{App, Window, WindowOptions, prelude::*};
use markdown::compat::theme_settings::{self, ThemeSettings};
use ui::prelude::*;

const FONTS: [&[u8]; 5] = [
    include_bytes!("../../../assets/fonts/IBMPlexSans-Regular.ttf"),
    include_bytes!("../../../assets/fonts/IBMPlexSans-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/IBMPlexSans-Italic.ttf"),
    include_bytes!("../../../assets/fonts/Lilex-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Lilex-Bold.ttf"),
];

struct Root {
    /// Tenu en vie ici ; les vues le liront au lot 2.
    #[cfg(target_family = "wasm")]
    _store: Option<gpui::Entity<store::ZraStore>>,
}

impl Render for Root {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(colors.panel_background)
            .text_color(colors.text)
            .child(Headline::new("ZRA"))
            .child(
                Label::new(env!("CARGO_PKG_VERSION"))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
    }
}

impl Root {
    #[cfg_attr(not(target_family = "wasm"), expect(unused_variables, reason = "le store n'existe que dans le navigateur"))]
    fn new(cx: &mut Context<Self>) -> Self {
        #[cfg(target_family = "wasm")]
        Self::start_store(cx);
        Self {
            #[cfg(target_family = "wasm")]
            _store: None,
        }
    }

    /// Langue et store : la page doit d'abord savoir qui la sert (relais, daemon).
    #[cfg(target_family = "wasm")]
    fn start_store(cx: &mut Context<Self>) {
        use zra_core::{i18n, settings::Settings};

        let settings = Settings::load(&web::WebPlatform);
        let language = settings.language.unwrap_or_else(|| i18n::resolve(&web::navigator_language()));
        i18n::set_language(language);

        cx.spawn(async move |this, cx| {
            let page = web::detect_page().await;
            log::info!("[zra] page {} (relais : {}, daemon : {})", page.origin, page.relay, page.daemon_origin);
            this.update(cx, |root, cx| {
                root._store = Some(cx.new(|cx| store::ZraStore::new(page, cx)));
            })
        })
        .detach_and_log_err(cx);
    }
}

fn run() {
    gpui_platform::application().run(|cx: &mut App| {
        let fonts = FONTS.iter().map(|font| Cow::Borrowed(*font)).collect();
        if let Err(error) = cx.text_system().add_fonts(fonts) {
            log::error!("polices : {error:#}");
            return;
        }
        theme_settings::init(ThemeSettings::default(), cx);
        cx.open_window(WindowOptions::default(), |_, cx| cx.new(Root::new))
            .detach_and_log_err(cx);
        cx.activate(true);
    });
}

fn main() {
    #[cfg(target_family = "wasm")]
    {
        gpui_platform::web_init();
        // `?debug` : journal détaillé (connexions, événements du store) dans la console.
        let search = web_sys::window().and_then(|window| window.location().search().ok()).unwrap_or_default();
        let debug = search.trim_start_matches('?').split('&').any(|parameter| parameter == "debug" || parameter.starts_with("debug="));
        if debug {
            log::set_max_level(log::LevelFilter::Debug);
        }
    }
    run();
}
