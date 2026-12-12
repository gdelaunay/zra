//! Client mobile de ZRA, en GPUI (wasm dans le navigateur, natif Android plus
//! tard). Plan : `PLAN-GPUI.md` à la racine du dépôt.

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

struct Root;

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

fn run() {
    gpui_platform::application().run(|cx: &mut App| {
        let fonts = FONTS.iter().map(|font| Cow::Borrowed(*font)).collect();
        if let Err(error) = cx.text_system().add_fonts(fonts) {
            log::error!("polices : {error:#}");
            return;
        }
        theme_settings::init(ThemeSettings::default(), cx);
        cx.open_window(WindowOptions::default(), |_, cx| cx.new(|_| Root))
            .detach_and_log_err(cx);
        cx.activate(true);
    });
}

fn main() {
    #[cfg(target_family = "wasm")]
    gpui_platform::web_init();
    run();
}
