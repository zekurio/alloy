//! User-made themes (`theme-custom.ts` and the palette generation in
//! `theme-colors.ts`): saved to the account, exported and imported as small
//! JSON files, and kept on this device so the first frame doesn't wait for
//! the server. Every stored color is a canonical `#rrggbb`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::color::{self, BLACK, Rgba, WHITE, color_or};
use super::{Appearance, ThemeColors, ThemeFamily, ThemeVariant, accent_alphas};
use crate::api::account::{UserTheme, UserThemeVariant};
use crate::i18n::{t, tf};

/// Name limits count UTF-16 code units, as the server's schema and the web's
/// `maxLength` do; see [`name_length`] and [`cut_name`].
pub const THEME_NAME_MAX_LENGTH: usize = 48;
pub const THEME_VARIANT_NAME_MAX_LENGTH: usize = 32;
pub const MAX_USER_THEMES: usize = 50;
/// Room for a light variant and several dark ones, as Catppuccin has.
pub const MAX_THEME_VARIANTS: usize = 8;
const THEME_FILE_VERSION: u64 = 2;
pub const THEME_SOURCE_MAX_BYTES: usize = 256 * 1024;

/// A name's length as JavaScript counts it, so an emoji takes two.
fn name_length(name: &str) -> usize {
    name.encode_utf16().count()
}

/// The longest start of `name` within `max` UTF-16 code units, never
/// splitting a character.
pub fn cut_name(name: &str, max: usize) -> &str {
    let mut length = 0;
    for (index, character) in name.char_indices() {
        length += character.len_utf16();
        if length > max {
            return &name[..index];
        }
    }
    name
}

/// One editable color of a theme, named for what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Background,
    Surface,
    SurfaceRaised,
    SurfaceSunken,
    Input,
    Border,
    BorderStrong,
    BorderEmphasis,
    Text,
    TextMuted,
    TextDim,
    TextFaint,
    Accent,
    AccentForeground,
    AccentHover,
    AccentActive,
    AccentDim,
    Success,
    Warning,
    Danger,
    Info,
    Live,
}

/// `THEME_COLOR_ROLES`, in the contract's order.
pub const ROLES: [Role; 22] = [
    Role::Background,
    Role::Surface,
    Role::SurfaceRaised,
    Role::SurfaceSunken,
    Role::Input,
    Role::Border,
    Role::BorderStrong,
    Role::BorderEmphasis,
    Role::Text,
    Role::TextMuted,
    Role::TextDim,
    Role::TextFaint,
    Role::Accent,
    Role::AccentForeground,
    Role::AccentHover,
    Role::AccentActive,
    Role::AccentDim,
    Role::Success,
    Role::Warning,
    Role::Danger,
    Role::Info,
    Role::Live,
];

impl Role {
    /// The role's camelCase name in theme files and the API.
    pub fn key(self) -> &'static str {
        match self {
            Role::Background => "background",
            Role::Surface => "surface",
            Role::SurfaceRaised => "surfaceRaised",
            Role::SurfaceSunken => "surfaceSunken",
            Role::Input => "input",
            Role::Border => "border",
            Role::BorderStrong => "borderStrong",
            Role::BorderEmphasis => "borderEmphasis",
            Role::Text => "text",
            Role::TextMuted => "textMuted",
            Role::TextDim => "textDim",
            Role::TextFaint => "textFaint",
            Role::Accent => "accent",
            Role::AccentForeground => "accentForeground",
            Role::AccentHover => "accentHover",
            Role::AccentActive => "accentActive",
            Role::AccentDim => "accentDim",
            Role::Success => "success",
            Role::Warning => "warning",
            Role::Danger => "danger",
            Role::Info => "info",
            Role::Live => "live",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        ROLES.into_iter().find(|role| role.key() == key)
    }

    /// The editor's English label (`ROLE_LABELS`), to translate with `t`.
    pub fn label(self) -> &'static str {
        match self {
            Role::Background => "Background",
            Role::Surface => "Surface",
            Role::SurfaceRaised => "Raised surface",
            Role::SurfaceSunken => "Sunken surface",
            Role::Input => "Input",
            Role::Border => "Border",
            Role::BorderStrong => "Strong border",
            Role::BorderEmphasis => "Emphasis border",
            Role::Text => "Text",
            Role::TextMuted => "Muted text",
            Role::TextDim => "Dim text",
            Role::TextFaint => "Faint text",
            Role::Accent => "Accent",
            Role::AccentForeground => "Text on accent",
            Role::AccentHover => "Accent hover",
            Role::AccentActive => "Accent pressed",
            Role::AccentDim => "Dim accent",
            Role::Success => "Success",
            Role::Warning => "Warning",
            Role::Danger => "Danger",
            Role::Info => "Info",
            Role::Live => "Live",
        }
    }
}

impl ThemeColors {
    /// Builds a palette by reading each role in turn (`themeColorsFrom`).
    pub fn from_fn(mut read: impl FnMut(Role) -> String) -> Self {
        Self {
            background: read(Role::Background),
            surface: read(Role::Surface),
            surface_raised: read(Role::SurfaceRaised),
            surface_sunken: read(Role::SurfaceSunken),
            input: read(Role::Input),
            border: read(Role::Border),
            border_strong: read(Role::BorderStrong),
            border_emphasis: read(Role::BorderEmphasis),
            text: read(Role::Text),
            text_muted: read(Role::TextMuted),
            text_dim: read(Role::TextDim),
            text_faint: read(Role::TextFaint),
            accent: read(Role::Accent),
            accent_foreground: read(Role::AccentForeground),
            accent_hover: read(Role::AccentHover),
            accent_active: read(Role::AccentActive),
            accent_dim: read(Role::AccentDim),
            success: read(Role::Success),
            warning: read(Role::Warning),
            danger: read(Role::Danger),
            info: read(Role::Info),
            live: read(Role::Live),
        }
    }

    pub fn get(&self, role: Role) -> &str {
        match role {
            Role::Background => &self.background,
            Role::Surface => &self.surface,
            Role::SurfaceRaised => &self.surface_raised,
            Role::SurfaceSunken => &self.surface_sunken,
            Role::Input => &self.input,
            Role::Border => &self.border,
            Role::BorderStrong => &self.border_strong,
            Role::BorderEmphasis => &self.border_emphasis,
            Role::Text => &self.text,
            Role::TextMuted => &self.text_muted,
            Role::TextDim => &self.text_dim,
            Role::TextFaint => &self.text_faint,
            Role::Accent => &self.accent,
            Role::AccentForeground => &self.accent_foreground,
            Role::AccentHover => &self.accent_hover,
            Role::AccentActive => &self.accent_active,
            Role::AccentDim => &self.accent_dim,
            Role::Success => &self.success,
            Role::Warning => &self.warning,
            Role::Danger => &self.danger,
            Role::Info => &self.info,
            Role::Live => &self.live,
        }
    }

    pub fn with(&self, role: Role, value: String) -> Self {
        let mut next = self.clone();
        let slot = match role {
            Role::Background => &mut next.background,
            Role::Surface => &mut next.surface,
            Role::SurfaceRaised => &mut next.surface_raised,
            Role::SurfaceSunken => &mut next.surface_sunken,
            Role::Input => &mut next.input,
            Role::Border => &mut next.border,
            Role::BorderStrong => &mut next.border_strong,
            Role::BorderEmphasis => &mut next.border_emphasis,
            Role::Text => &mut next.text,
            Role::TextMuted => &mut next.text_muted,
            Role::TextDim => &mut next.text_dim,
            Role::TextFaint => &mut next.text_faint,
            Role::Accent => &mut next.accent,
            Role::AccentForeground => &mut next.accent_foreground,
            Role::AccentHover => &mut next.accent_hover,
            Role::AccentActive => &mut next.accent_active,
            Role::AccentDim => &mut next.accent_dim,
            Role::Success => &mut next.success,
            Role::Warning => &mut next.warning,
            Role::Danger => &mut next.danger,
            Role::Info => &mut next.info,
            Role::Live => &mut next.live,
        };
        *slot = value;
        next
    }
}

/// The roles a theme file sets; the rest are derived.
pub type ColorOverrides = HashMap<Role, String>;

/// Where each derived step sits between background (0) and text (1), by how
/// the background reads (`RAMP_POSITIONS`).
fn ramp_position(tone: Appearance, role: Role) -> f32 {
    match (tone, role) {
        (Appearance::Dark, Role::Surface) => 0.046,
        (Appearance::Dark, Role::SurfaceRaised) => 0.092,
        (Appearance::Dark, Role::Input) => 0.144,
        (Appearance::Dark, Role::Border) => 0.184,
        (Appearance::Dark, Role::BorderStrong) => 0.264,
        (Appearance::Dark, Role::BorderEmphasis) => 0.391,
        (Appearance::Dark, Role::TextFaint) => 0.598,
        (Appearance::Dark, Role::TextDim) => 0.655,
        (Appearance::Dark, Role::TextMuted) => 0.782,
        (Appearance::Light, Role::Surface) => 0.019,
        (Appearance::Light, Role::SurfaceRaised) => 0.038,
        (Appearance::Light, Role::Input) => 0.063,
        (Appearance::Light, Role::Border) => 0.114,
        (Appearance::Light, Role::BorderStrong) => 0.19,
        (Appearance::Light, Role::BorderEmphasis) => 0.367,
        (Appearance::Light, Role::TextFaint) => 0.62,
        (Appearance::Light, Role::TextDim) => 0.62,
        (Appearance::Light, Role::TextMuted) => 0.747,
        _ => 0.,
    }
}

const RAMP_ROLES: [Role; 9] = [
    Role::Surface,
    Role::SurfaceRaised,
    Role::Input,
    Role::Border,
    Role::BorderStrong,
    Role::BorderEmphasis,
    Role::TextDim,
    Role::TextMuted,
    Role::TextFaint,
];

const STATUS_ROLES: [Role; 5] = [
    Role::Success,
    Role::Warning,
    Role::Danger,
    Role::Info,
    Role::Live,
];

/// Alloy's own anchors, used for whatever a theme leaves out
/// (`DEFAULT_ANCHORS`).
fn anchor(appearance: Appearance, role: Role) -> &'static str {
    match (appearance, role) {
        (Appearance::Dark, Role::Background) => "oklch(0.19 0 0)",
        (Appearance::Dark, Role::Accent) => "#d0c4eb",
        (Appearance::Dark, Role::Warning) => "oklch(0.82 0.18 90)",
        (Appearance::Light, Role::Background) => "oklch(0.99 0 0)",
        (Appearance::Light, Role::Accent) => "#5d4f96",
        (Appearance::Light, Role::Warning) => "oklch(0.62 0.15 75)",
        (_, Role::Success) => "oklch(0.72 0.19 145)",
        (_, Role::Danger) => "oklch(0.65 0.24 25)",
        (_, Role::Info) => "oklch(0.72 0.15 230)",
        (_, Role::Live) => "oklch(0.65 0.25 25)",
        _ => "#808080",
    }
}

pub fn default_background(appearance: Appearance) -> &'static str {
    anchor(appearance, Role::Background)
}

pub fn default_accent(appearance: Appearance) -> &'static str {
    anchor(appearance, Role::Accent)
}

fn tone_of(background: Rgba) -> Appearance {
    if color::is_dark(background) {
        Appearance::Dark
    } else {
        Appearance::Light
    }
}

/// Canonical `#rrggbb` for any CSS color, or None when it isn't one.
pub fn normalize_color(value: &str) -> Option<String> {
    color::parse(value).map(Rgba::hex)
}

/// Every role as `#rrggbb`, the form custom themes are stored in.
pub fn canonical_colors(colors: &ThemeColors) -> ThemeColors {
    ThemeColors::from_fn(|role| {
        let value = colors.get(role);
        normalize_color(value).unwrap_or_else(|| value.to_owned())
    })
}

/// Canonical `#rrggbb` for a color that may be translucent, flattened over
/// the background it will sit on.
pub fn opaque_color(value: &str, background: &str) -> Option<String> {
    let color = color::parse(value)?;
    if color.a >= 1. {
        return Some(color.hex());
    }
    Some(color::composite(color_or(background, "#000000"), color, color.a).hex())
}

/// Near-white or near-black text carrying a trace of the background's hue.
fn default_text(background: Rgba) -> Rgba {
    let dark = color::is_dark(background);
    color::ensure_contrast(
        color::mix(
            background,
            if dark { WHITE } else { BLACK },
            if dark { 0.97 } else { 0.82 },
        ),
        background,
        7.,
    )
}

fn fit_accent(seed: &str, background: Rgba) -> Rgba {
    let tone = tone_of(background);
    color::ensure_tinted_contrast(
        color_or(seed, default_accent(tone)),
        background,
        accent_alphas(tone).0,
        4.5,
    )
}

struct AccentFamily {
    foreground: String,
    hover: String,
    active: String,
    dim: String,
}

fn derive_accent_family(accent: Rgba, background: Rgba) -> AccentFamily {
    let dark = color::is_dark(background);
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
    AccentFamily {
        foreground: foreground.hex(),
        hover: hover.hex(),
        active: active.hex(),
        dim: color::mix(accent, background, 0.58).hex(),
    }
}

/// Fills in every role a theme leaves out (`completeThemeColors`). Text
/// comes from the background, the ramp sits between the two, and the accent
/// family follows the accent.
pub fn complete_colors(appearance: Appearance, overrides: &ColorOverrides) -> ThemeColors {
    let set = |role: Role| overrides.get(&role).cloned();
    let anchor_background = anchor(appearance, Role::Background);
    let background = color_or(
        overrides
            .get(&Role::Background)
            .map_or(anchor_background, String::as_str),
        anchor_background,
    );
    let tone = tone_of(background);
    let text = match overrides.get(&Role::Text) {
        Some(value) => color_or(value, &default_text(background).hex()),
        None => default_text(background),
    };
    let mut ramp = HashMap::new();
    for role in RAMP_ROLES {
        let value = set(role)
            .unwrap_or_else(|| color::mix(background, text, ramp_position(tone, role)).hex());
        ramp.insert(role, value);
    }
    let anchor_accent = anchor(appearance, Role::Accent);
    let accent_value = set(Role::Accent).unwrap_or_else(|| anchor_accent.to_owned());
    let family = derive_accent_family(color_or(&accent_value, anchor_accent), background);
    let status = |role: Role| {
        set(role).unwrap_or_else(|| {
            color::ensure_contrast(
                color_or(anchor(appearance, role), "#808080"),
                background,
                3.,
            )
            .hex()
        })
    };
    let surface_sunken = set(Role::SurfaceSunken).unwrap_or_else(|| match tone {
        Appearance::Dark => color::mix(background, BLACK, 0.36).hex(),
        Appearance::Light => ramp[&Role::Input].clone(),
    });
    ThemeColors::from_fn(|role| match role {
        Role::Background => set(role).unwrap_or_else(|| background.hex()),
        Role::Text => set(role).unwrap_or_else(|| text.hex()),
        Role::SurfaceSunken => surface_sunken.clone(),
        Role::Accent => accent_value.clone(),
        Role::AccentForeground => set(role).unwrap_or_else(|| family.foreground.clone()),
        Role::AccentHover => set(role).unwrap_or_else(|| family.hover.clone()),
        Role::AccentActive => set(role).unwrap_or_else(|| family.active.clone()),
        Role::AccentDim => set(role).unwrap_or_else(|| family.dim.clone()),
        role if STATUS_ROLES.contains(&role) => status(role),
        role => ramp[&role].clone(),
    })
}

/// The guided "two colors" palette (`generateThemeColors`): a background and
/// an accent, with the accent nudged until it reads on that background and
/// on its own tint.
pub fn generate_colors(appearance: Appearance, background: &str, accent: &str) -> ThemeColors {
    let background = color_or(background, default_background(appearance));
    let overrides = HashMap::from([
        (Role::Background, background.hex()),
        (Role::Accent, fit_accent(accent, background).hex()),
    ]);
    complete_colors(appearance, &overrides)
}

/// Recomputes the accent family after the accent itself was edited.
pub fn with_derived_accent_family(colors: &ThemeColors) -> ThemeColors {
    let family = derive_accent_family(
        color_or(&colors.accent, default_accent(Appearance::Dark)),
        color_or(&colors.background, "#000000"),
    );
    ThemeColors {
        accent_foreground: family.foreground,
        accent_hover: family.hover,
        accent_active: family.active,
        accent_dim: family.dim,
        ..colors.clone()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomVariant {
    /// Unique within its theme; the theme choice stores `<theme id>:<id>`.
    pub id: String,
    /// None names it by its appearance, such as "Dark" or "Dark 2".
    pub name: Option<String>,
    pub appearance: Appearance,
    pub colors: ThemeColors,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomTheme {
    pub id: String,
    pub name: String,
    /// At least one, in the order the theme's card shows them.
    pub variants: Vec<CustomVariant>,
    /// Saved from the guided editor, which only asks for background and
    /// accent.
    #[serde(default)]
    pub guided: bool,
}

/// A theme read from a file, before it has an id.
#[derive(Clone, Debug)]
pub struct ThemeDraft {
    pub name: String,
    pub variants: Vec<CustomVariant>,
}

fn appearance_from(value: &str) -> Option<Appearance> {
    match value {
        "light" => Some(Appearance::Light),
        "dark" => Some(Appearance::Dark),
        _ => None,
    }
}

fn appearance_key(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::Light => "light",
        Appearance::Dark => "dark",
    }
}

/// The account's copy of a theme, with any roles it predates derived.
pub fn from_account(theme: &UserTheme) -> CustomTheme {
    CustomTheme {
        id: theme.id.clone(),
        name: theme.name.clone(),
        variants: theme
            .variants
            .iter()
            .filter_map(|variant| {
                let appearance = appearance_from(&variant.appearance)?;
                let overrides = variant
                    .colors
                    .iter()
                    .filter_map(|(key, value)| {
                        Some((Role::from_key(key)?, value.as_str()?.to_owned()))
                    })
                    .collect();
                Some(CustomVariant {
                    id: variant.id.clone(),
                    name: variant.name.clone(),
                    appearance,
                    colors: complete_colors(appearance, &overrides),
                })
            })
            .collect(),
        guided: theme.guided,
    }
}

pub fn to_account(theme: &CustomTheme) -> UserTheme {
    UserTheme {
        id: theme.id.clone(),
        name: theme.name.clone(),
        guided: theme.guided,
        variants: theme
            .variants
            .iter()
            .map(|variant| UserThemeVariant {
                id: variant.id.clone(),
                name: variant.name.clone(),
                appearance: appearance_key(variant.appearance).to_owned(),
                colors: colors_map(&canonical_colors(&variant.colors)),
            })
            .collect(),
    }
}

fn colors_map(colors: &ThemeColors) -> Map<String, Value> {
    ROLES
        .into_iter()
        .map(|role| {
            (
                role.key().to_owned(),
                Value::String(colors.get(role).to_owned()),
            )
        })
        .collect()
}

fn random_hex(bytes: usize) -> String {
    let random = uuid::Uuid::new_v4();
    random.as_bytes()[..bytes]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn new_theme_id() -> String {
    format!("custom-{}", random_hex(6))
}

/// A variant id that none of `taken` has yet.
pub fn new_variant_id(taken: &[CustomVariant]) -> String {
    loop {
        let id = random_hex(4);
        if !taken.iter().any(|variant| variant.id == id) {
            return id;
        }
    }
}

/// The variant's name, or its appearance when it has none. Unnamed variants
/// of the same appearance are numbered from the second on: "Dark", "Dark 2".
pub fn variant_label(variants: &[CustomVariant], variant: &CustomVariant) -> String {
    if let Some(name) = variant.name.as_deref().map(str::trim)
        && !name.is_empty()
    {
        return name.to_owned();
    }
    unnamed_label(variants, &variant.id, variant.appearance)
}

/// What an unnamed variant with `id` reads as among `variants`.
pub fn unnamed_label(variants: &[CustomVariant], id: &str, appearance: Appearance) -> String {
    let word = match appearance {
        Appearance::Light => t("Light"),
        Appearance::Dark => t("Dark"),
    };
    let unnamed = |candidate: &&CustomVariant| {
        candidate.appearance == appearance
            && candidate
                .name
                .as_deref()
                .is_none_or(|name| name.trim().is_empty())
    };
    let number = variants
        .iter()
        .filter(unnamed)
        .position(|candidate| candidate.id == id)
        .map_or(0, |index| index + 1);
    if number > 1 {
        tf(
            "{appearance} {number}",
            &[("appearance", &word), ("number", &number)],
        )
        .to_string()
    } else {
        word.to_string()
    }
}

pub fn family(theme: &CustomTheme) -> ThemeFamily {
    ThemeFamily {
        id: theme.id.clone(),
        label: theme.name.clone(),
        variants: theme
            .variants
            .iter()
            .map(|variant| ThemeVariant {
                id: format!("{}:{}", theme.id, variant.id),
                label: variant_label(&theme.variants, variant),
                appearance: variant.appearance,
                colors: variant.colors.clone(),
            })
            .collect(),
        custom: true,
        local: false,
    }
}

/// The exported file (`serializeThemeFile`): versioned so the format can
/// grow. Unnamed variants leave the name out.
pub fn serialize_file(name: &str, variants: &[CustomVariant]) -> String {
    let variants: Vec<Value> = variants
        .iter()
        .map(|variant| {
            let mut entry = Map::new();
            if let Some(name) = variant.name.as_deref().filter(|name| !name.is_empty()) {
                entry.insert("name".into(), name.into());
            }
            entry.insert(
                "appearance".into(),
                appearance_key(variant.appearance).into(),
            );
            entry.insert("colors".into(), Value::Object(colors_map(&variant.colors)));
            Value::Object(entry)
        })
        .collect();
    let mut file = Map::new();
    file.insert("version".into(), THEME_FILE_VERSION.into());
    file.insert("name".into(), name.into());
    file.insert("variants".into(), Value::Array(variants));
    let mut text = serde_json::to_string_pretty(&Value::Object(file)).unwrap_or_default();
    text.push('\n');
    text
}

/// A file name for an exported theme: `aurora.alloy-theme.json`.
pub fn export_file_name(name: &str) -> String {
    let mut slug = String::new();
    for character in name.to_lowercase().chars() {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            slug.push(character);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    let slug = if slug.is_empty() { "theme" } else { slug };
    format!("{slug}.alloy-theme.json")
}

pub struct ThemeSource {
    pub text: String,
    /// File name, shown before the file's errors.
    pub name: Option<String>,
}

/// Reads Alloy theme files, as [`serialize_file`] writes them.
pub fn import_sources(sources: &[ThemeSource]) -> (Vec<ThemeDraft>, Vec<String>) {
    let mut themes = Vec::new();
    let mut errors = Vec::new();
    for source in sources {
        match parse_source(&source.text) {
            Ok(theme) => themes.push(theme),
            Err(error) => errors.push(match &source.name {
                Some(file) => {
                    tf("{file}: {error}", &[("file", file), ("error", &error)]).to_string()
                }
                None => error,
            }),
        }
    }
    (themes, errors)
}

/// Gives a theme name that doesn't collide with `taken`, adding " 2", " 3",
/// and so on.
pub fn unique_name(name: &str, taken: &[String]) -> String {
    let names: Vec<String> = taken.iter().map(|name| name.to_lowercase()).collect();
    if !names.contains(&name.to_lowercase()) {
        return name.to_owned();
    }
    let mut index = 2;
    loop {
        let suffix = format!(" {index}");
        let room = THEME_NAME_MAX_LENGTH.saturating_sub(name_length(&suffix));
        let candidate = format!("{}{suffix}", cut_name(name, room));
        if !names.contains(&candidate.to_lowercase()) {
            return candidate;
        }
        index += 1;
    }
}

/// Reads one Alloy theme file; the error says what's wrong with it.
pub fn parse_source(text: &str) -> Result<ThemeDraft, String> {
    if text.len() > THEME_SOURCE_MAX_BYTES {
        return Err(t("Theme files can be at most 256 KB.").to_string());
    }
    let json: Value =
        serde_json::from_str(text).map_err(|_| t("This isn't valid JSON.").to_string())?;
    let Value::Object(json) = json else {
        return Err(t("Expected a theme object.").to_string());
    };
    let Some(version) = json.get("version") else {
        return Err(t("Expected an Alloy theme.").to_string());
    };
    if version.as_f64() != Some(THEME_FILE_VERSION as f64) {
        return Err(t("Unsupported theme file version.").to_string());
    }
    let name = json
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if name.is_empty() || name_length(name) > THEME_NAME_MAX_LENGTH {
        return Err(tf(
            "A theme needs a name of 1 to {max} characters.",
            &[("max", &THEME_NAME_MAX_LENGTH)],
        )
        .to_string());
    }
    let variants = parse_variants(json.get("variants"))?;
    if variants.is_empty() {
        return Err(t("A theme needs light or dark colors.").to_string());
    }
    if variants.len() > MAX_THEME_VARIANTS {
        return Err(tf(
            "A theme can have at most {max} variants.",
            &[("max", &MAX_THEME_VARIANTS)],
        )
        .to_string());
    }
    Ok(ThemeDraft {
        name: name.to_owned(),
        variants,
    })
}

fn parse_variants(value: Option<&Value>) -> Result<Vec<CustomVariant>, String> {
    let list_error = || t("Expected a list of variants.").to_string();
    let Some(Value::Array(entries)) = value else {
        return Err(list_error());
    };
    let mut variants: Vec<CustomVariant> = Vec::new();
    for entry in entries {
        let Value::Object(entry) = entry else {
            return Err(list_error());
        };
        let Some(appearance) = entry
            .get("appearance")
            .and_then(Value::as_str)
            .and_then(appearance_from)
        else {
            return Err(t("A variant's appearance must be \"light\" or \"dark\".").to_string());
        };
        let empty = Value::Object(Map::new());
        let colors = parse_colors(appearance, entry.get("colors").unwrap_or(&empty))?;
        variants.push(CustomVariant {
            id: new_variant_id(&variants),
            name: variant_name(entry.get("name")),
            appearance,
            colors,
        });
    }
    Ok(variants)
}

/// A trimmed name that fits, or None for one that's missing or blank.
pub fn variant_name(value: Option<&Value>) -> Option<String> {
    let name = value?.as_str()?;
    clean_variant_name(name)
}

/// `name`, trimmed and cut to the variant name limit; None when blank.
pub fn clean_variant_name(name: &str) -> Option<String> {
    let name = cut_name(name.trim(), THEME_VARIANT_NAME_MAX_LENGTH).trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// How a JSON value reads in an error, as JavaScript's `String()` would.
fn display_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Object(_) => "[object Object]".to_owned(),
        Value::Array(items) => items
            .iter()
            .map(display_value)
            .collect::<Vec<_>>()
            .join(","),
        other => other.to_string(),
    }
}

fn parse_colors(appearance: Appearance, value: &Value) -> Result<ThemeColors, String> {
    let Value::Object(value) = value else {
        return Err(tf(
            "Expected {appearance} colors to be an object.",
            &[("appearance", &appearance_key(appearance))],
        )
        .to_string());
    };
    let not_a_color = |value: &Value| {
        tf(
            "\"{value}\" isn't a color.",
            &[("value", &display_value(value))],
        )
        .to_string()
    };
    let background = match value.get("background") {
        Some(Value::String(background)) => opaque_color(background, default_background(appearance))
            .ok_or_else(|| not_a_color(&Value::String(background.clone())))?,
        _ => default_background(appearance).to_owned(),
    };
    let mut overrides = ColorOverrides::new();
    for (key, color) in value {
        let Some(role) = Role::from_key(key) else {
            return Err(tf("Unknown theme color \"{key}\".", &[("key", key)]).to_string());
        };
        let normalized = color
            .as_str()
            .and_then(|color| opaque_color(color, &background))
            .ok_or_else(|| not_a_color(color))?;
        overrides.insert(role, normalized);
    }
    Ok(complete_colors(appearance, &overrides))
}

/// Keeps the stored themes that are whole: a valid id, a name, and variants
/// whose every role is a `#rrggbb` (`normalizeCustomThemes`).
pub fn normalize_stored(themes: Vec<CustomTheme>) -> Vec<CustomTheme> {
    let mut kept: Vec<CustomTheme> = Vec::new();
    for theme in themes.into_iter().take(MAX_USER_THEMES) {
        if !valid_theme_id(&theme.id)
            || kept.iter().any(|existing| existing.id == theme.id)
            || theme.name.trim().is_empty()
        {
            continue;
        }
        let mut variants: Vec<CustomVariant> = Vec::new();
        for variant in theme.variants.into_iter().take(MAX_THEME_VARIANTS) {
            let whole = ROLES
                .into_iter()
                .all(|role| is_hex(variant.colors.get(role)));
            if valid_variant_id(&variant.id)
                && whole
                && !variants.iter().any(|existing| existing.id == variant.id)
            {
                variants.push(CustomVariant {
                    name: variant.name.as_deref().and_then(clean_variant_name),
                    ..variant
                });
            }
        }
        if variants.is_empty() {
            continue;
        }
        kept.push(CustomTheme {
            name: cut_name(theme.name.trim(), THEME_NAME_MAX_LENGTH).to_owned(),
            variants,
            ..theme
        });
    }
    kept
}

fn is_hex(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..]
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

fn valid_theme_id(id: &str) -> bool {
    id.strip_prefix("custom-").is_some_and(|hex| {
        (8..=32).contains(&hex.len())
            && hex
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    })
}

fn valid_variant_id(id: &str) -> bool {
    (1..=16).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_ascii_lowercase())
}
