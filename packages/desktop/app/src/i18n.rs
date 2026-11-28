//! English-keyed translations, from the web app's catalogs
//! (`assets/i18n/*.json`, written by `scripts/generate-catalogs.ts`).

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use gpui_kit::SharedString;
use rust_embed::RustEmbed;
use serde::Deserialize;

#[derive(RustEmbed)]
#[folder = "assets/i18n"]
struct Catalogs;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Catalog {
    label: String,
    language_tag: String,
    messages: HashMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    En,
    De,
}

impl Locale {
    pub const ALL: [Locale; 2] = [Locale::En, Locale::De];

    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::De => "Deutsch",
        }
    }

    pub fn from_code(value: &str) -> Option<Self> {
        let value = value.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|locale| {
            value == locale.code()
                || value.starts_with(&format!("{}-", locale.code()))
                || value.starts_with(&format!("{}_", locale.code()))
        })
    }
}

struct State {
    locale: Locale,
    catalogs: HashMap<&'static str, Catalog>,
}

fn state() -> &'static RwLock<State> {
    static STATE: OnceLock<RwLock<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        let mut catalogs = HashMap::new();
        for locale in Locale::ALL {
            if let Some(file) = Catalogs::get(&format!("{}.json", locale.code()))
                && let Ok(catalog) = serde_json::from_slice::<Catalog>(&file.data)
            {
                debug_assert!(!catalog.label.is_empty() && !catalog.language_tag.is_empty());
                catalogs.insert(locale.code(), catalog);
            }
        }
        RwLock::new(State {
            locale: Locale::En,
            catalogs,
        })
    })
}

/// The OS language, from the POSIX locale variables.
pub fn system_locale() -> Locale {
    ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .flat_map(|value| value.split(':').map(str::to_owned).collect::<Vec<_>>())
        .find_map(|value| Locale::from_code(&value))
        .unwrap_or(Locale::En)
}

pub fn set_locale(locale: Locale) {
    state().write().expect("i18n lock").locale = locale;
}

pub fn locale() -> Locale {
    state().read().expect("i18n lock").locale
}

fn lookup(key: &str) -> String {
    let state = state().read().expect("i18n lock");
    state
        .catalogs
        .get(state.locale.code())
        .and_then(|catalog| catalog.messages.get(key))
        .cloned()
        .unwrap_or_else(|| key.to_owned())
}

/// Translates `key`.
pub fn t(key: &str) -> SharedString {
    lookup(key).into()
}

/// Translates `key` and fills its `{name}` placeholders.
pub fn tf(key: &str, values: &[(&str, &dyn std::fmt::Display)]) -> SharedString {
    interpolate(&lookup(key), values).into()
}

/// Picks `one` or `other` by `count`, then fills `{count}` and `values`.
pub fn tp(
    count: u64,
    one: &str,
    other: &str,
    values: &[(&str, &dyn std::fmt::Display)],
) -> SharedString {
    let key = if count == 1 { one } else { other };
    let mut all: Vec<(&str, &dyn std::fmt::Display)> = vec![("count", &count)];
    all.extend_from_slice(values);
    interpolate(&lookup(key), &all).into()
}

fn interpolate(template: &str, values: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end)
                if after[..end]
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_') =>
            {
                let name = &after[..end];
                match values.iter().find(|(key, _)| *key == name) {
                    Some((_, value)) => out.push_str(&value.to_string()),
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[end + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}
