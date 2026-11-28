//! The account group's panels.

pub mod account;
pub mod appearance;
pub mod general;
mod hex_color_input;
pub mod profile;
pub mod storage;
mod theme_editor;
mod theme_import;

use gpui_kit::*;

use crate::api::{PublicUser, SessionUser};
use crate::app::AppState;
use crate::runtime;

/// Puts the user a write returned into the session, so the header and every
/// panel show it, the way `updateUser` applies its response to the session.
pub fn apply_user(user: SessionUser, cx: &mut App) {
    crate::theme::sync::session_changed(&user, cx);
    if let Some(connection) = cx.global_mut::<AppState>().connection.as_mut()
        && connection.user.id == user.id
    {
        connection.user = user;
    }
    cx.refresh_windows();
}

/// Takes the avatar and banner from an upload's response.
fn apply_media(user: PublicUser, cx: &mut App) {
    if let Some(mut current) = AppState::user(cx).filter(|current| current.id == user.id) {
        current.image = user.image;
        current.banner = user.banner;
        apply_user(current, cx);
    }
}

/// After a profile write: refetches the session and marks every clip list,
/// which shows the uploader's name and avatar, stale (`refreshProfile`).
fn refresh_profile(cx: &mut App) {
    refresh_session(cx);
    crate::pages::invalidate_clips(cx);
}

/// Refetches the session after a write (`refreshAfterWrite`); a failure
/// keeps what the write returned.
pub fn refresh_session(cx: &mut App) {
    let Some(api) = AppState::api(cx) else { return };
    let task = runtime::io(async move { api.session().await });
    cx.spawn(async move |cx| match task.await {
        Ok(Some(session)) => cx.update(|cx| apply_user(session.user, cx)),
        Ok(None) => {}
        Err(error) => log::warn!("Could not refresh the session: {error:#}"),
    })
    .detach();
}
