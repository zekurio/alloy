//! Bundled assets: Alloy's icons, logo, fonts, and theme presets, with
//! gpui-kit's icon set behind them for the icons its components draw.

use std::borrow::Cow;

use anyhow::Result;
use gpui_kit::{App, AssetSource, SharedString};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "assets"]
#[exclude = "*.txt"]
struct Embedded;

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }
        match Embedded::get(path) {
            Some(file) => Ok(Some(file.data)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut entries: Vec<SharedString> = Embedded::iter()
            .filter(|name| name.starts_with(path))
            .map(|name| SharedString::from(name.into_owned()))
            .collect();
        entries.extend(gpui_kit::assets::Assets.list(path).unwrap_or_default());
        Ok(entries)
    }
}

/// Registers DM Sans and IBM Plex Mono, the web app's fonts.
pub fn load_fonts(cx: &mut App) {
    let fonts: Vec<Cow<'static, [u8]>> = Embedded::iter()
        .filter(|name| name.starts_with("fonts/") && name.ends_with(".ttf"))
        .filter_map(|name| Embedded::get(&name).map(|file| file.data))
        .collect();
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        log::warn!("Could not load the bundled fonts: {error:#}");
    }
}
