//! The app's theme: Alloy's palettes (the bundled presets of the web app and
//! the user's own), resolved into the tokens the web app's CSS uses, plus the
//! same palette projected onto gpui-component's theme so its controls match.

pub mod color;
pub mod custom;
pub mod local;
pub mod sync;

use std::rc::Rc;

use gpui_kit::component::theme::{Theme, ThemeConfig, ThemeMode as ComponentMode};
use gpui_kit::{App, Global, Hsla, WindowAppearance};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};

use color::{BLACK, Rgba, WHITE, color_or};

#[derive(RustEmbed)]
#[folder = "assets"]
#[include = "themes.json"]
struct ThemeAssets;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    Light,
    Dark,
}

/// Whether the app follows the OS appearance or forces one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// One palette's editable roles, as theme files store them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeColors {
    pub background: String,
    pub surface: String,
    pub surface_raised: String,
    pub surface_sunken: String,
    pub input: String,
    pub border: String,
    pub border_strong: String,
    pub border_emphasis: String,
    pub text: String,
    pub text_muted: String,
    pub text_dim: String,
    pub text_faint: String,
    pub accent: String,
    pub accent_foreground: String,
    pub accent_hover: String,
    pub accent_active: String,
    pub accent_dim: String,
    pub success: String,
    pub warning: String,
    pub danger: String,
    pub info: String,
    pub live: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThemeVariant {
    pub id: String,
    pub label: String,
    pub appearance: Appearance,
    pub colors: ThemeColors,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThemeFamily {
    pub id: String,
    pub label: String,
    pub variants: Vec<ThemeVariant>,
    /// One of the account's themes ([`AlloyTheme::custom`]).
    #[serde(default)]
    pub custom: bool,
    /// Read from a file in the themes folder ([`AlloyTheme::local`]).
    #[serde(default)]
    pub local: bool,
}

pub const DEFAULT_LIGHT: &str = "alloy-light";
pub const DEFAULT_DARK: &str = "alloy-dark";

/// The per-device theme choice, synced with the account like the web app's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemePreferences {
    pub mode: ThemeMode,
    pub light: String,
    pub dark: String,
    pub sync: bool,
}

impl Default for ThemePreferences {
    fn default() -> Self {
        Self {
            mode: ThemeMode::System,
            light: DEFAULT_LIGHT.into(),
            dark: DEFAULT_DARK.into(),
            sync: true,
        }
    }
}

/// Resolved design tokens, named after the web app's CSS custom properties.
#[derive(Clone, Debug)]
pub struct Palette {
    pub appearance: Appearance,
    pub background: Hsla,
    pub surface: Hsla,
    pub surface_raised: Hsla,
    pub surface_sunken: Hsla,
    pub input: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    pub border_emphasis: Hsla,
    pub neutral_500: Hsla,
    pub neutral_800: Hsla,
    pub foreground: Hsla,
    pub foreground_muted: Hsla,
    pub foreground_dim: Hsla,
    pub foreground_faint: Hsla,
    pub accent: Hsla,
    pub accent_foreground: Hsla,
    pub accent_hover: Hsla,
    pub accent_active: Hsla,
    pub accent_soft: Hsla,
    pub accent_border: Hsla,
    pub accent_glow: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub warning_soft: Hsla,
    pub danger: Hsla,
    pub danger_soft: Hsla,
    pub info: Hsla,
    pub info_soft: Hsla,
    pub live: Hsla,
    /// The shadow under menus, popovers, and dialogs.
    pub floating_shadow: Hsla,
    /// The backdrop behind dialogs: the background at 60%, as the web's
    /// `MODAL_OVERLAY_CLASS_NAME`.
    pub overlay: Hsla,
    raw: RawPalette,
}

/// The same tokens before conversion, for gpui-component's theme config.
#[derive(Clone, Debug)]
struct RawPalette {
    background: Rgba,
    surface: Rgba,
    surface_raised: Rgba,
    surface_sunken: Rgba,
    input: Rgba,
    border: Rgba,
    border_strong: Rgba,
    foreground: Rgba,
    foreground_muted: Rgba,
    foreground_dim: Rgba,
    accent: Rgba,
    accent_foreground: Rgba,
    accent_hover: Rgba,
    accent_active: Rgba,
    accent_soft: Rgba,
    danger: Rgba,
    success: Rgba,
    warning: Rgba,
    info: Rgba,
}

/// Opacity of the translucent accent tokens by how the background reads.
fn accent_alphas(appearance: Appearance) -> (f32, f32, f32) {
    match appearance {
        Appearance::Dark => (0.22, 0.55, 0.38),
        Appearance::Light => (0.12, 0.4, 0.28),
    }
}

impl Palette {
    /// Ports `themeColorDeclarations`: every CSS token from a palette's roles.
    pub fn from_colors(colors: &ThemeColors) -> Self {
        let parse = |value: &str| color_or(value, "#808080");
        let background = color_or(&colors.background, "#000000");
        let accent = color_or(&colors.accent, "#d0c4eb");
        let tone = if color::is_dark(background) {
            Appearance::Dark
        } else {
            Appearance::Light
        };
        let (soft, border, glow) = accent_alphas(tone);
        let soft_alpha = color::contrast_safe_tint_alpha(accent, background, soft, 4.55);
        let midpoint = |a: &str, b: &str| color::mix(parse(a), parse(b), 0.5);
        let status = |value: &str| {
            let color = parse(value);
            (color, color::soft(color, 0.12))
        };
        let (success, _) = status(&colors.success);
        let (warning, warning_soft) = status(&colors.warning);
        let (danger, danger_soft) = status(&colors.danger);
        let (info, info_soft) = status(&colors.info);
        let (live, _) = status(&colors.live);
        let raw = RawPalette {
            background,
            surface: parse(&colors.surface),
            surface_raised: parse(&colors.surface_raised),
            surface_sunken: parse(&colors.surface_sunken),
            input: parse(&colors.input),
            border: parse(&colors.border),
            border_strong: parse(&colors.border_strong),
            foreground: parse(&colors.text),
            foreground_muted: parse(&colors.text_muted),
            foreground_dim: parse(&colors.text_dim),
            accent,
            accent_foreground: parse(&colors.accent_foreground),
            accent_hover: parse(&colors.accent_hover),
            accent_active: parse(&colors.accent_active),
            accent_soft: accent.with_alpha(soft_alpha),
            danger,
            success,
            warning,
            info,
        };
        let floating_shadow = match tone {
            Appearance::Dark => BLACK.with_alpha(0.55),
            Appearance::Light => BLACK.with_alpha(0.1),
        };
        let overlay = overlay_rgba(background);
        Self {
            appearance: tone,
            background: background.hsla(),
            surface: raw.surface.hsla(),
            surface_raised: raw.surface_raised.hsla(),
            surface_sunken: raw.surface_sunken.hsla(),
            input: raw.input.hsla(),
            border: raw.border.hsla(),
            border_strong: raw.border_strong.hsla(),
            border_emphasis: parse(&colors.border_emphasis).hsla(),
            neutral_500: midpoint(&colors.border_emphasis, &colors.text_dim).hsla(),
            neutral_800: midpoint(&colors.text_muted, &colors.text).hsla(),
            foreground: raw.foreground.hsla(),
            foreground_muted: raw.foreground_muted.hsla(),
            foreground_dim: raw.foreground_dim.hsla(),
            foreground_faint: parse(&colors.text_faint).hsla(),
            accent: accent.hsla(),
            accent_foreground: raw.accent_foreground.hsla(),
            accent_hover: raw.accent_hover.hsla(),
            accent_active: raw.accent_active.hsla(),
            accent_soft: raw.accent_soft.hsla(),
            accent_border: accent.with_alpha(border).hsla(),
            accent_glow: accent.with_alpha(glow).hsla(),
            success: success.hsla(),
            warning: warning.hsla(),
            warning_soft: warning_soft.hsla(),
            danger: danger.hsla(),
            danger_soft: danger_soft.hsla(),
            info: info.hsla(),
            info_soft: info_soft.hsla(),
            live: live.hsla(),
            floating_shadow: floating_shadow.hsla(),
            overlay: overlay.hsla(),
            raw,
        }
    }

    /// gpui-component's theme config for this palette, so inputs, menus,
    /// dialogs, switches, and sliders draw with Alloy's tokens.
    fn component_config(&self) -> ThemeConfig {
        let p = &self.raw;
        let mode = match self.appearance {
            Appearance::Dark => "dark",
            Appearance::Light => "light",
        };
        let hex = |color: Rgba| color.hex_alpha();
        let white_on = |color: Rgba| hex(color::readable_foreground(color));
        let colors: Vec<(&str, String)> = vec![
            ("background", hex(p.background)),
            ("foreground", hex(p.foreground)),
            ("border", hex(p.border)),
            ("input.border", hex(p.border)),
            ("ring", hex(p.accent)),
            ("caret", hex(p.foreground)),
            ("selection.background", hex(p.accent_soft)),
            ("accent.background", hex(p.surface_raised)),
            ("accent.foreground", hex(p.foreground)),
            ("muted.background", hex(p.surface_raised)),
            ("muted.foreground", hex(p.foreground_dim)),
            ("popover.background", hex(p.surface_raised)),
            ("popover.foreground", hex(p.foreground)),
            ("primary.background", hex(p.accent)),
            ("primary.foreground", hex(p.accent_foreground)),
            ("primary.hover.background", hex(p.accent_hover)),
            ("primary.active.background", hex(p.accent_active)),
            ("secondary.background", hex(p.surface_raised)),
            ("secondary.foreground", hex(p.foreground)),
            ("secondary.hover.background", hex(p.input)),
            ("secondary.active.background", hex(p.border)),
            ("button.background", hex(p.surface_raised)),
            ("button.foreground", hex(p.foreground)),
            ("button.hover.background", hex(p.input)),
            ("button.active.background", hex(p.border)),
            ("danger.background", hex(p.danger)),
            ("danger.foreground", white_on(p.danger)),
            (
                "danger.hover.background",
                hex(color::mix(p.danger, WHITE, 0.1)),
            ),
            (
                "danger.active.background",
                hex(color::mix(p.danger, BLACK, 0.1)),
            ),
            ("success.background", hex(p.success)),
            ("success.foreground", white_on(p.success)),
            ("warning.background", hex(p.warning)),
            ("warning.foreground", white_on(p.warning)),
            ("info.background", hex(p.info)),
            ("info.foreground", white_on(p.info)),
            ("list.background", hex(p.surface_raised)),
            ("list.hover.background", hex(p.input)),
            ("list.active.background", hex(p.accent_soft)),
            ("list.active.border", hex(p.accent.with_alpha(0.55))),
            ("list.even.background", hex(p.surface_raised)),
            ("list.head.background", hex(p.surface_raised)),
            ("list.highlight.foreground", hex(p.accent)),
            ("scrollbar.background", "#00000000".to_owned()),
            ("scrollbar.thumb.background", hex(p.border)),
            ("scrollbar.thumb.hover.background", hex(p.border_strong)),
            ("switch.background", hex(p.input)),
            ("switch.thumb.background", hex(p.foreground)),
            ("slider.background", hex(p.accent)),
            ("slider.thumb.background", hex(p.foreground)),
            ("progress.bar.background", hex(p.accent)),
            ("skeleton.background", hex(p.surface_raised)),
            ("tab.background", "#00000000".to_owned()),
            ("tab.active.background", hex(p.surface_raised)),
            ("tab.active.foreground", hex(p.foreground)),
            ("tab.foreground", hex(p.foreground_muted)),
            ("tab_bar.background", hex(p.surface)),
            ("tab_bar.segmented.background", hex(p.surface_sunken)),
            ("sidebar.background", hex(p.surface_sunken)),
            ("sidebar.foreground", hex(p.foreground_muted)),
            ("sidebar.border", hex(p.border)),
            ("sidebar.accent.background", hex(p.surface_raised)),
            ("sidebar.accent.foreground", hex(p.foreground)),
            ("sidebar.primary.background", hex(p.accent)),
            ("sidebar.primary.foreground", hex(p.accent_foreground)),
            ("title_bar.background", hex(p.surface)),
            ("title_bar.border", hex(p.border)),
            ("overlay", hex(overlay_rgba(self.raw.background))),
            ("window.border", hex(p.border)),
            ("link", hex(p.accent)),
            ("link.hover", hex(p.accent_hover)),
            ("link.active", hex(p.accent_active)),
            ("group_box.background", hex(p.surface)),
            ("group_box.foreground", hex(p.foreground)),
            ("table.background", hex(p.surface)),
            ("table.head.background", hex(p.surface_raised)),
            ("table.head.foreground", hex(p.foreground_muted)),
            ("table.hover.background", hex(p.surface_raised)),
            ("table.row.border", hex(p.border)),
            ("drop_target.background", hex(p.accent_soft)),
            ("drag.border", hex(p.accent)),
            ("description_list.label.background", hex(p.surface_raised)),
            ("description_list.label.foreground", hex(p.foreground_muted)),
            ("accordion.background", hex(p.surface)),
        ];
        let mut colors_map = serde_json::Map::new();
        for (key, value) in colors {
            colors_map.insert(key.to_owned(), serde_json::Value::String(value));
        }
        let mut config = serde_json::Map::new();
        config.insert("name".into(), "Alloy".into());
        config.insert("mode".into(), mode.into());
        config.insert("font.family".into(), FONT_SANS.into());
        config.insert("font.size".into(), 16.0.into());
        config.insert("mono_font.family".into(), FONT_MONO.into());
        config.insert("mono_font.size".into(), 13.0.into());
        config.insert("radius".into(), 6.into());
        config.insert("radius.lg".into(), 8.into());
        config.insert("shadow".into(), false.into());
        config.insert("colors".into(), serde_json::Value::Object(colors_map));
        let config = serde_json::Value::Object(config);
        serde_json::from_value(config).expect("the theme config matches gpui-component's schema")
    }
}

fn overlay_rgba(background: Rgba) -> Rgba {
    background.with_alpha(0.6)
}

pub const FONT_SANS: &str = "DM Sans";
pub const FONT_MONO: &str = "IBM Plex Mono";

/// DM Sans's stylistic sets the web app enables (`font-feature-settings`).
pub fn sans_features() -> gpui_kit::FontFeatures {
    gpui_kit::FontFeatures(std::sync::Arc::new(vec![
        ("ss01".into(), 1),
        ("cv11".into(), 1),
    ]))
}

/// The live theme. Views read [`AlloyTheme::palette`] through
/// [`ActivePalette`]; changes go through [`AlloyTheme::update`], which
/// repaints every window.
pub struct AlloyTheme {
    pub families: Vec<ThemeFamily>,
    pub preferences: ThemePreferences,
    /// The accents the server's admins chose for the Alloy theme.
    pub server_accents: ServerAccents,
    pub system: Appearance,
    pub appearance: Appearance,
    pub palette: Palette,
    light: Palette,
    dark: Palette,
    /// The user's own themes; [`Self::families`] lists them after the
    /// bundled ones.
    pub custom: Vec<custom::CustomTheme>,
    /// The themes in this device's themes folder, listed after the user's.
    pub local: Vec<local::LocalTheme>,
    /// Why files in the themes folder didn't load, one line per file.
    pub local_errors: Vec<String>,
    /// The theme editor's unsaved palette, shown in its appearance until the
    /// editor closes.
    pub preview: Option<ThemePreview>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThemePreview {
    pub appearance: Appearance,
    pub colors: ThemeColors,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct ServerAccents {
    pub light: Option<String>,
    pub dark: Option<String>,
}

impl Global for AlloyTheme {}

pub trait ActivePalette {
    fn palette(&self) -> &Palette;
}

impl ActivePalette for App {
    fn palette(&self) -> &Palette {
        &self.global::<AlloyTheme>().palette
    }
}

impl AlloyTheme {
    pub fn builtin_families() -> Vec<ThemeFamily> {
        let file = ThemeAssets::get("themes.json").expect("themes.json is embedded");
        serde_json::from_slice(&file.data).expect("themes.json is valid")
    }

    /// The variant `id` names, or Alloy's own for that appearance.
    pub fn variant(&self, id: &str, appearance: Appearance) -> ThemeVariant {
        let find = |id: &str| {
            self.families
                .iter()
                .flat_map(|family| family.variants.iter())
                .find(|variant| variant.id == id && variant.appearance == appearance)
                .cloned()
        };
        find(id)
            .or_else(|| {
                find(match appearance {
                    Appearance::Light => DEFAULT_LIGHT,
                    Appearance::Dark => DEFAULT_DARK,
                })
            })
            .expect("the bundled themes include Alloy's light and dark")
    }

    /// The variant each appearance uses, as chosen or Alloy's own.
    pub fn chosen(&self, appearance: Appearance) -> ThemeVariant {
        let id = match appearance {
            Appearance::Light => &self.preferences.light,
            Appearance::Dark => &self.preferences.dark,
        };
        self.variant(id, appearance)
    }

    /// The appearance on screen, ignoring any preview.
    pub fn chosen_appearance(&self) -> Appearance {
        match self.preferences.mode {
            ThemeMode::System => self.system,
            ThemeMode::Light => Appearance::Light,
            ThemeMode::Dark => Appearance::Dark,
        }
    }

    /// Ports `themeVariantColors`: a variant's colors as they show. The
    /// server's accent only tints Alloy's own variants.
    pub fn variant_colors(&self, variant: &ThemeVariant) -> ThemeColors {
        let seed = match variant.appearance {
            Appearance::Light => self.server_accents.light.as_deref(),
            Appearance::Dark => self.server_accents.dark.as_deref(),
        };
        match seed {
            Some(seed) if variant.id == DEFAULT_LIGHT || variant.id == DEFAULT_DARK => {
                with_theme_accent(&variant.colors, seed)
            }
            _ => variant.colors.clone(),
        }
    }

    /// Replaces the user's themes, listing them after the bundled ones.
    pub fn set_custom(&mut self, themes: Vec<custom::CustomTheme>) {
        self.custom = themes;
        self.rebuild_families();
    }

    /// Replaces the themes read from the themes folder.
    pub fn set_local(&mut self, scan: local::LocalScan) {
        self.local = scan.themes;
        self.local_errors = scan.errors;
        self.rebuild_families();
    }

    /// The local theme behind a family, if it came from the themes folder.
    pub fn local_theme(&self, family_id: &str) -> Option<&local::LocalTheme> {
        self.local.iter().find(|theme| theme.family.id == family_id)
    }

    /// Bundled, then the account's, then the themes folder's.
    fn rebuild_families(&mut self) {
        let mut families = Self::builtin_families();
        families.extend(self.custom.iter().map(custom::family));
        families.extend(self.local.iter().map(|theme| theme.family.clone()));
        self.families = families;
    }

    fn resolve(&mut self) {
        let palette_for = |theme: &Self, appearance: Appearance| {
            if let Some(preview) = &theme.preview
                && preview.appearance == appearance
            {
                return Palette::from_colors(&preview.colors);
            }
            Palette::from_colors(&theme.variant_colors(&theme.chosen(appearance)))
        };
        self.light = palette_for(self, Appearance::Light);
        self.dark = palette_for(self, Appearance::Dark);
        self.appearance = match &self.preview {
            Some(preview) => preview.appearance,
            None => self.chosen_appearance(),
        };
        self.palette = match self.appearance {
            Appearance::Light => self.light.clone(),
            Appearance::Dark => self.dark.clone(),
        };
    }

    /// Changes the theme and repaints every window.
    pub fn update(cx: &mut App, change: impl FnOnce(&mut AlloyTheme)) {
        let theme = cx.global_mut::<AlloyTheme>();
        change(theme);
        theme.resolve();
        apply_component_theme(cx);
        cx.refresh_windows();
    }

    pub fn set_system_appearance(appearance: WindowAppearance, cx: &mut App) {
        let system = appearance_of(appearance);
        if cx.global::<AlloyTheme>().system != system {
            Self::update(cx, |theme| theme.system = system);
        }
    }
}

pub fn appearance_of(appearance: WindowAppearance) -> Appearance {
    match appearance {
        WindowAppearance::Light | WindowAppearance::VibrantLight => Appearance::Light,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
    }
}

/// Ports `withThemeAccent`: replaces the accent, fitted for contrast against
/// this palette's background, and rederives the accent family.
fn with_theme_accent(colors: &ThemeColors, seed: &str) -> ThemeColors {
    let background = color_or(&colors.background, "#000000");
    let dark = color::is_dark(background);
    let tone = if dark {
        Appearance::Dark
    } else {
        Appearance::Light
    };
    let fallback = if dark { "#d0c4eb" } else { "#5d4f96" };
    let accent = color::ensure_tinted_contrast(
        color_or(seed, fallback),
        background,
        accent_alphas(tone).0,
        4.5,
    );
    let foreground = color::readable_foreground(accent);
    let hover = color::ensure_contrast(
        color::mix(
            accent,
            if dark { WHITE } else { BLACK },
            if dark { 0.12 } else { 0.14 },
        ),
        foreground,
        4.5,
    );
    let active = color::ensure_contrast(
        color::mix(
            accent,
            if dark { BLACK } else { WHITE },
            if dark { 0.14 } else { 0.12 },
        ),
        foreground,
        4.5,
    );
    ThemeColors {
        accent: accent.hex(),
        accent_foreground: foreground.hex(),
        accent_hover: hover.hex(),
        accent_active: active.hex(),
        accent_dim: color::mix(accent, background, 0.58).hex(),
        ..colors.clone()
    }
}

fn apply_component_theme(cx: &mut App) {
    let theme = cx.global::<AlloyTheme>();
    let light = Rc::new(theme.light.component_config());
    let dark = Rc::new(theme.dark.component_config());
    let mode = match theme.appearance {
        Appearance::Light => ComponentMode::Light,
        Appearance::Dark => ComponentMode::Dark,
    };
    let component = Theme::global_mut(cx);
    component.light_theme = light;
    component.dark_theme = dark;
    Theme::change(mode, None, cx);
}

/// Installs the theme. `preferences` come from the saved settings; the
/// window's appearance arrives once it opens.
pub fn init(preferences: ThemePreferences, cx: &mut App) {
    let system = appearance_of(cx.window_appearance());
    let families = AlloyTheme::builtin_families();
    let placeholder = Palette::from_colors(
        &families[0]
            .variants
            .iter()
            .find(|variant| variant.id == DEFAULT_DARK)
            .expect("Alloy dark is bundled")
            .colors,
    );
    let mut theme = AlloyTheme {
        families,
        preferences,
        server_accents: ServerAccents::default(),
        system,
        appearance: system,
        palette: placeholder.clone(),
        light: placeholder.clone(),
        dark: placeholder,
        custom: Vec::new(),
        local: Vec::new(),
        local_errors: Vec::new(),
        preview: None,
    };
    theme.resolve();
    cx.set_global(theme);
    apply_component_theme(cx);
}
