//! Endpoints for the account settings: the profile and its media, sessions,
//! the danger zone, clip data, and the theme the account syncs.

use std::path::Path;

use futures::StreamExt as _;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt as _;

use super::*;

/// The `PATCH /api/auth/user` body; absent fields stay as they are.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clip_announcements_enabled: Option<bool>,
}

#[derive(Deserialize)]
struct UserUpdate {
    user: SessionUser,
}

/// One of the signed-in user's sessions (`AuthSessionSummary`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AuthSession {
    pub id: String,
    /// The session that made this request.
    pub current: bool,
    /// `desktop` or `browser`.
    pub client_kind: String,
    pub device_name: Option<String>,
    pub browser: Option<String>,
    pub os: Option<String>,
    pub ip_address: Option<String>,
    pub created_at: String,
    pub last_seen_at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileMedia {
    Avatar,
    Banner,
}

impl ProfileMedia {
    fn segment(self) -> &'static str {
        match self {
            Self::Avatar => "avatar",
            Self::Banner => "banner",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeletedClips {
    deleted: u64,
    has_more: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DisabledState {
    disabled_at: Option<String>,
}

/// A custom theme as the account stores it (`UserTheme`); the theme module
/// owns its meaning.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserTheme {
    pub id: String,
    pub name: String,
    pub guided: bool,
    pub variants: Vec<UserThemeVariant>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserThemeVariant {
    pub id: String,
    /// Null names it by its appearance, such as "Dark 2".
    pub name: Option<String>,
    /// `light` or `dark`.
    pub appearance: String,
    /// A `#rrggbb` per role, keyed by the contract's camelCase role names.
    pub colors: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct UserThemes {
    themes: Vec<UserTheme>,
}

#[derive(Deserialize)]
struct SavedTheme {
    theme: UserTheme,
}

impl Api {
    /// Saves profile fields and returns the saved user.
    pub async fn update_user(&self, patch: &UserPatch) -> Result<SessionUser> {
        let update: UserUpdate = self
            .send_json(Method::PATCH, "/api/auth/user", patch)
            .await?;
        Ok(update.user)
    }

    /// Saves the theme choice the account's devices share
    /// (`SyncedThemePreferences`) and returns the saved user.
    pub async fn update_theme_preferences(
        &self,
        preferences: &serde_json::Value,
    ) -> Result<SessionUser> {
        let update: UserUpdate = self
            .send_json(Method::PUT, "/api/auth/user/theme", preferences)
            .await?;
        Ok(update.user)
    }

    pub async fn user_themes(&self) -> Result<Vec<UserTheme>> {
        Ok(self
            .get::<UserThemes>("/api/auth/user/themes")
            .await?
            .themes)
    }

    /// Creates or replaces the theme under its client-made id and returns
    /// the saved copy.
    pub async fn save_user_theme(&self, theme: &UserTheme) -> Result<UserTheme> {
        let body = serde_json::json!({
            "name": theme.name,
            "guided": theme.guided,
            "variants": theme.variants,
        });
        let saved: SavedTheme = self
            .send_json(
                Method::PUT,
                &format!("/api/auth/user/themes/{}", segment(&theme.id)),
                &body,
            )
            .await?;
        Ok(saved.theme)
    }

    pub async fn delete_user_theme(&self, id: &str) -> Result<()> {
        self.send_empty(
            Method::DELETE,
            &format!("/api/auth/user/themes/{}", segment(id)),
        )
        .await
    }

    /// Uploads an avatar or banner image (already cropped) and returns the
    /// user with its new URL.
    pub async fn upload_profile_media(
        &self,
        kind: ProfileMedia,
        bytes: Vec<u8>,
        mime: &'static str,
    ) -> Result<PublicUser> {
        let part = reqwest::multipart::Part::bytes(bytes)
            .file_name(kind.segment())
            .mime_str(mime)?;
        let form = reqwest::multipart::Form::new().part("file", part);
        let path = format!("/api/users/me/{}/upload", kind.segment());
        let response = self
            .send(self.request(Method::POST, &path).multipart(form))
            .await?;
        Ok(response.json().await?)
    }

    pub async fn remove_profile_media(&self, kind: ProfileMedia) -> Result<PublicUser> {
        let response = self
            .send(self.request(Method::DELETE, &format!("/api/users/me/{}", kind.segment())))
            .await?;
        Ok(response.json().await?)
    }

    pub async fn auth_sessions(&self) -> Result<Vec<AuthSession>> {
        self.get("/api/auth/sessions").await
    }

    pub async fn revoke_session(&self, id: &str) -> Result<()> {
        self.send_empty(
            Method::DELETE,
            &format!("/api/auth/sessions/{}", segment(id)),
        )
        .await
    }

    pub async fn revoke_other_sessions(&self) -> Result<()> {
        self.send_empty(Method::POST, "/api/auth/sessions/revoke-others")
            .await
    }

    /// Hides the account until it is reactivated; returns `disabledAt`.
    pub async fn disable_account(&self) -> Result<Option<String>> {
        let response = self
            .send(self.request(Method::POST, "/api/users/me/disable"))
            .await?;
        Ok(response.json::<DisabledState>().await?.disabled_at)
    }

    /// `POST /api/users/me/reactivate`: reactivates an account its owner
    /// disabled. An administrator's suspension stays.
    pub async fn reactivate_account(&self) -> Result<()> {
        self.send_empty(Method::POST, "/api/users/me/reactivate")
            .await
    }

    pub async fn delete_account(&self) -> Result<()> {
        self.send_empty(Method::DELETE, "/api/auth/user").await
    }

    /// Deletes every clip the user uploaded, one server batch at a time.
    pub async fn delete_all_clips(&self) -> Result<()> {
        loop {
            let response = self
                .send(self.request(Method::DELETE, "/api/users/me/clips"))
                .await?;
            let batch: DeletedClips = response.json().await?;
            if batch.deleted == 0 || !batch.has_more {
                return Ok(());
            }
        }
    }

    /// Streams the zip of the user's original clip files to `target`. A
    /// failed download leaves no partial file behind.
    pub async fn download_all_clips(&self, target: &Path) -> Result<()> {
        let response = self
            .send(self.request(Method::GET, "/api/users/me/clips/download"))
            .await?;
        let partial = target.with_extension("zip.part");
        let result = async {
            let mut file = tokio::fs::File::create(&partial).await?;
            let mut body = response.bytes_stream();
            while let Some(chunk) = body.next().await {
                file.write_all(&chunk?).await?;
            }
            file.flush().await?;
            drop(file);
            tokio::fs::rename(&partial, target).await?;
            anyhow::Ok(())
        }
        .await;
        if result.is_err() {
            let _ = tokio::fs::remove_file(&partial).await;
        }
        result
    }
}
