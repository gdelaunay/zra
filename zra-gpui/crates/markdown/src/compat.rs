//! Remplace `language`, `settings`, `theme_settings` et `util` de Zed, qui
//! tirent le graphe de l'éditeur (fs, git, rpc, tree-sitter…) ou du code C
//! (zstd) et ne compilent pas en wasm. Mêmes noms que les originaux : le code
//! de `markdown` ne change que par ses imports.

pub mod util {
    pub use gpui_util::{ResultExt, maybe};

    pub mod markdown {
        /// Copie de `util::markdown::generate_heading_slug`.
        pub fn generate_heading_slug(text: &str) -> String {
            text.trim()
                .chars()
                .filter_map(|c| {
                    if c.is_alphanumeric() || c == '-' || c == '_' {
                        Some(c.to_lowercase().next().unwrap_or(c))
                    } else if c == ' ' {
                        Some('-')
                    } else {
                        None
                    }
                })
                .collect()
        }
    }
}

pub mod language {
    use std::ops::Range;
    use std::path::Path;
    use std::sync::Arc;

    use anyhow::{Result, anyhow};
    use gpui::SharedString;

    pub use rope::{OffsetUtf16, Rope};
    pub use sum_tree::Bias;

    #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub struct LanguageName(pub SharedString);

    impl AsRef<str> for LanguageName {
        fn as_ref(&self) -> &str {
            self.0.as_ref()
        }
    }

    impl From<&'static str> for LanguageName {
        fn from(name: &'static str) -> Self {
            Self(name.into())
        }
    }

    /// Id d'un style de coloration ; aucun n'est produit sans grammaire.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct HighlightId(u32);

    impl From<HighlightId> for usize {
        fn from(id: HighlightId) -> Self {
            id.0 as usize
        }
    }

    #[derive(Clone, Default, Debug)]
    pub struct ResolvedHighlights {
        pub sources: (),
        pub runs: Arc<[(Range<usize>, HighlightId)]>,
    }

    impl ResolvedHighlights {
        pub fn is_current(&self) -> bool {
            true
        }
    }

    #[derive(Clone, Debug)]
    pub struct LanguageScope;

    /// Langage sans grammaire : pas de coloration.
    #[derive(Debug)]
    pub struct Language {
        name: LanguageName,
    }

    impl Language {
        pub fn name(&self) -> LanguageName {
            self.name.clone()
        }

        pub fn default_scope(&self) -> LanguageScope {
            LanguageScope
        }

        pub fn highlight_text_resolved(&self, _text: &str, _range: Range<usize>) -> ResolvedHighlights {
            ResolvedHighlights::default()
        }
    }

    /// Registre vide : aucun langage n'est résolu.
    pub struct LanguageRegistry;

    impl LanguageRegistry {
        pub async fn language_for_name_or_extension(&self, name: &str) -> Result<Arc<Language>> {
            Err(anyhow!("langage inconnu : {name}"))
        }

        pub async fn language_for_name(&self, name: &str) -> Result<Arc<Language>> {
            Err(anyhow!("langage inconnu : {name}"))
        }

        pub async fn load_language_for_file_path(&self, path: &Path) -> Result<Arc<Language>> {
            Err(anyhow!("langage inconnu : {}", path.display()))
        }
    }

    #[derive(Copy, Clone, Eq, PartialEq, PartialOrd, Ord, Debug)]
    pub enum CharKind {
        Whitespace,
        Punctuation,
        Word,
    }

    /// Classement de `language::CharClassifier`, sans les caractères de mot
    /// propres à un langage.
    pub struct CharClassifier;

    impl CharClassifier {
        pub fn new(_scope: Option<LanguageScope>) -> Self {
            Self
        }

        pub fn kind(&self, c: char) -> CharKind {
            if c.is_alphanumeric() || c == '_' {
                CharKind::Word
            } else if c.is_whitespace() {
                CharKind::Whitespace
            } else {
                CharKind::Punctuation
            }
        }
    }
}

pub mod settings {
    use gpui::App;

    pub trait Settings {
        fn get_global(cx: &App) -> &Self;
    }
}

pub mod theme_settings {
    use gpui::{App, Font, FontFeatures, FontWeight, Global, Pixels, SharedString, font, px};
    pub use theme::BufferLineHeight;
    use theme::{LoadThemes, ThemeSettingsProvider, UiDensity};

    /// Polices et tailles lues par `markdown` et `ui`.
    pub struct ThemeSettings {
        pub ui_font: Font,
        pub ui_font_size: Pixels,
        pub buffer_font: Font,
        pub buffer_font_size: Pixels,
        pub buffer_line_height: BufferLineHeight,
        pub ui_density: UiDensity,
    }

    /// Équivalent de `theme_settings::init` : thème de base, réglages, et
    /// le provider que `ui` lit.
    pub fn init(settings: ThemeSettings, cx: &mut App) {
        theme::init(LoadThemes::JustBase, cx);
        cx.set_global(settings);
        theme::set_theme_settings_provider(Box::new(Provider), cx);
    }

    struct Provider;

    impl ThemeSettingsProvider for Provider {
        fn ui_font<'a>(&'a self, cx: &'a App) -> &'a Font {
            &cx.global::<ThemeSettings>().ui_font
        }

        fn buffer_font<'a>(&'a self, cx: &'a App) -> &'a Font {
            &cx.global::<ThemeSettings>().buffer_font
        }

        fn ui_font_size(&self, cx: &App) -> Pixels {
            cx.global::<ThemeSettings>().ui_font_size
        }

        fn buffer_font_size(&self, cx: &App) -> Pixels {
            cx.global::<ThemeSettings>().buffer_font_size
        }

        fn ui_density(&self, cx: &App) -> UiDensity {
            cx.global::<ThemeSettings>().ui_density
        }
    }

    impl Global for ThemeSettings {}

    impl Default for ThemeSettings {
        fn default() -> Self {
            let mut buffer_font = font("Lilex");
            buffer_font.features = FontFeatures::disable_ligatures();
            Self {
                ui_font: font("IBM Plex Sans"),
                ui_font_size: px(16.),
                buffer_font,
                buffer_font_size: px(15.),
                buffer_line_height: BufferLineHeight::default(),
                ui_density: UiDensity::default(),
            }
        }
    }

    impl super::settings::Settings for ThemeSettings {
        fn get_global(cx: &App) -> &Self {
            cx.global::<Self>()
        }
    }

    impl ThemeSettings {
        pub fn ui_font_size(&self, _cx: &App) -> Pixels {
            self.ui_font_size
        }

        pub fn buffer_font_size(&self, _cx: &App) -> Pixels {
            self.buffer_font_size
        }

        pub fn agent_ui_font_size(&self, _cx: &App) -> Pixels {
            self.ui_font_size
        }

        pub fn agent_buffer_font_size(&self, _cx: &App) -> Pixels {
            self.buffer_font_size
        }

        pub fn markdown_preview_font_size(&self, _cx: &App) -> Pixels {
            self.ui_font_size
        }

        pub fn agent_ui_font_family(&self) -> &SharedString {
            &self.ui_font.family
        }

        pub fn agent_buffer_font_family(&self) -> &SharedString {
            &self.buffer_font.family
        }

        pub fn markdown_preview_font_family(&self) -> &SharedString {
            &self.ui_font.family
        }

        pub fn markdown_preview_code_font_family(&self) -> &SharedString {
            &self.buffer_font.family
        }

        pub fn mermaid_font_family(&self) -> &SharedString {
            &self.ui_font.family
        }

        pub fn markdown_preview_heading_font_weight(&self) -> FontWeight {
            FontWeight::SEMIBOLD
        }
    }
}
