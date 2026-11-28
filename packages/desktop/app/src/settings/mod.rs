//! The settings dialog (`/settings/$section` in the web app): a sidebar of
//! sections in three groups (account, desktop, administration), a search
//! field, and the selected section's panel with a shared save bar.

pub mod admin;
pub mod desktop;
mod dialog;
pub mod panel;
pub mod save;
pub mod sections;
pub mod user;

use gpui_kit::*;

pub use dialog::{relocalize, set_overlay};
pub use sections::Section;

/// Opens settings at `section`, or the first section.
pub fn open(section: Option<Section>, window: &mut Window, cx: &mut App) {
    dialog::open(section.unwrap_or(Section::Profile), window, cx);
}
