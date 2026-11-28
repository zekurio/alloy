//! Endpoints for the administration settings (`packages/api`'s
//! `admin-config.ts` and `admin-resources.ts`). Every runtime-config
//! mutation answers with the whole [`AdminConfig`].

use serde::Deserialize;
use serde_json::Value;

use super::*;

/// `AdminRuntimeConfig`, with the defaults (environment, else Alloy's own)
/// each field resets to.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminConfig {
    pub open_registrations: bool,
    pub passkey_enabled: bool,
    pub require_auth_to_browse: bool,
    pub oidc: OidcConfig,
    pub limits: LimitsConfig,
    pub upload_limits: UploadLimits,
    pub appearance: AppearanceConfig,
    pub transcoding: TranscodingConfig,
    pub defaults: AdminDefaults,
    #[serde(rename = "authBaseURL")]
    pub auth_base_url: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminDefaults {
    pub oidc: OidcConfig,
    pub limits: LimitsConfig,
    pub upload_limits: UploadLimits,
    pub appearance: AppearanceConfig,
    pub transcoding: TranscodingConfig,
}

/// `AdminOidcConfig`. The client secret never comes back; its source says
/// where the one in use is set.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OidcConfig {
    pub enabled: bool,
    pub display_name: String,
    pub client_id: String,
    #[serde(default)]
    pub issuer_url: Option<String>,
    #[serde(default)]
    pub authorization_url: Option<String>,
    #[serde(default)]
    pub token_url: Option<String>,
    #[serde(default)]
    pub user_info_url: Option<String>,
    pub scopes: Vec<String>,
    pub allow_sign_up: bool,
    pub manage_usernames: bool,
    pub pkce: bool,
    pub token_auth_method: String,
    pub fetch_user_info: bool,
    pub uid_claim: String,
    pub username_claim: String,
    pub avatar_claim: String,
    pub quota_claim: String,
    pub role_claim: String,
    /// "settings", "environment", or none.
    pub client_secret_source: Option<String>,
}

/// `LimitsConfig`: no quota means unlimited storage.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitsConfig {
    pub default_storage_quota_bytes: Option<u64>,
    pub upload_ttl_sec: u64,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceConfig {
    pub login_splash: LoginSplash,
    #[serde(default)]
    pub accent_colors: AccentColors,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginSplash {
    pub enabled: bool,
    pub blur_px: f32,
    pub darken_opacity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoCodec {
    H264,
    Hevc,
    Av1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HardwareAcceleration {
    None,
    Nvenc,
    Qsv,
    Vaapi,
    Videotoolbox,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscodingConfig {
    pub video_codec: VideoCodec,
    pub hardware_acceleration: HardwareAcceleration,
    pub vaapi_device: String,
    pub quality: u32,
    pub audio_bitrate_kbps: u32,
    pub tiers: Vec<RenditionTier>,
}

/// `RenditionTierConfig`: a tier without a codec follows the default one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenditionTier {
    pub height: u32,
    pub max_fps: u32,
    pub maxrate_kbps: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codec: Option<VideoCodec>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub og: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscodingCapabilities {
    pub version: Option<String>,
    pub jellyfin: bool,
    pub encoders: Vec<EncoderProbe>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct EncoderProbe {
    pub codec: VideoCodec,
    pub acceleration: HardwareAcceleration,
    pub status: ProbeStatus,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProbeStatus {
    Ok,
    Failed,
    Missing,
}

/// A clip shown on the login backdrop.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginBackdrop {
    pub id: String,
    pub thumb_version: String,
}

#[derive(Deserialize)]
struct LoginBackdrops {
    clips: Vec<LoginBackdrop>,
}

/// `AdminUserStorageRow`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUser {
    pub id: String,
    pub username: String,
    pub image: Option<String>,
    pub role: UserRole,
    pub status: UserStatus,
    /// Set while the person suspended their own account.
    pub disabled_at: Option<String>,
    pub admin_suspended_at: Option<String>,
    pub storage_quota_bytes: Option<u64>,
    pub storage_used_bytes: u64,
    pub clip_count: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserRole {
    User,
    Admin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserStatus {
    Active,
    Disabled,
}

/// `AdminUsersResponse`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUsersPage {
    pub users: Vec<AdminUser>,
    pub next_cursor: Option<String>,
    pub total: u64,
}

/// A one-time link that lets one person create a passkey.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyLink {
    pub url: String,
    pub expires_at: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GameAssetRole {
    Hero,
    Grid,
    Logo,
    Icon,
}

impl GameAssetRole {
    pub fn key(self) -> &'static str {
        match self {
            Self::Hero => "hero",
            Self::Grid => "grid",
            Self::Logo => "logo",
            Self::Icon => "icon",
        }
    }
}

/// `SteamGridDBAsset`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SteamGridAsset {
    pub id: i64,
    pub url: String,
    #[serde(default)]
    pub thumb: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub style: Option<String>,
}

#[derive(Deserialize)]
struct SteamGridArtwork {
    assets: Vec<SteamGridAsset>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WebhookProvider {
    Discord,
    Fluxer,
    Generic,
}

/// `AdminWebhookRow`: the secret only as `secret_set`, and a message
/// webhook's token masked in `url`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminWebhook {
    pub id: String,
    pub name: String,
    pub provider: WebhookProvider,
    pub url: String,
    pub secret_set: bool,
    pub enabled: bool,
    pub last_delivery_at: Option<String>,
    pub last_delivery_status: Option<i64>,
    pub last_delivery_error: Option<String>,
    pub consecutive_failures: u32,
}

/// `AdminWebhookTestResult`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WebhookTestResult {
    pub ok: bool,
    pub status: Option<i64>,
    pub error: Option<String>,
}

/// A new game's metadata and artwork, sent as one multipart request.
pub struct NewGame {
    pub name: String,
    pub release_date: Option<String>,
    pub assets: Vec<(GameAssetRole, Vec<u8>, String)>,
}

impl Api {
    pub async fn admin_config(&self) -> Result<AdminConfig> {
        self.get("/api/admin/runtime-config").await
    }

    /// Saves part of the runtime config: `section` is the route
    /// (`upload-limits`, `limits`, `auth-config`, `oidc`, `appearance`,
    /// `transcoding`) and `method` the one it takes.
    pub async fn update_admin_config(
        &self,
        method: Method,
        section: &str,
        body: &Value,
    ) -> Result<AdminConfig> {
        self.send_json(method, &format!("/api/admin/{section}"), body)
            .await
    }

    pub async fn transcoding_capabilities(&self, refresh: bool) -> Result<TranscodingCapabilities> {
        let path = with_query(
            "/api/admin/transcoding/capabilities",
            &[("refresh", refresh.then(|| "true".to_owned()))],
        );
        self.get(&path).await
    }

    pub async fn login_backdrops(&self) -> Result<Vec<LoginBackdrop>> {
        Ok(self
            .get::<LoginBackdrops>("/api/auth-config/backdrops")
            .await?
            .clips)
    }

    pub fn backdrop_url(&self, clip: &LoginBackdrop) -> String {
        let path = with_query(
            &format!("/api/clips/{}/thumbnail", segment(&clip.id)),
            &[
                ("v", Some(clip.thumb_version.clone())),
                ("w", Some((ThumbWidth::W640 as u32).to_string())),
            ],
        );
        self.url(&path).to_string()
    }

    pub async fn admin_users(
        &self,
        cursor: Option<String>,
        search: Option<String>,
    ) -> Result<AdminUsersPage> {
        self.get(&with_query(
            "/api/admin/users",
            &[("cursor", cursor), ("search", search)],
        ))
        .await
    }

    pub async fn create_invite(&self) -> Result<PasskeyLink> {
        self.send_json(Method::POST, "/api/admin/invites", &serde_json::json!({}))
            .await
    }

    pub async fn admin_update_user(&self, id: &str, body: &Value) -> Result<AdminUser> {
        self.send_json(
            Method::PATCH,
            &format!("/api/admin/users/{}", segment(id)),
            body,
        )
        .await
    }

    pub async fn create_passkey_link(&self, id: &str) -> Result<PasskeyLink> {
        let path = format!("/api/admin/users/{}/passkey-link", segment(id));
        self.send_json(Method::POST, &path, &serde_json::json!({}))
            .await
    }

    pub async fn delete_user(&self, id: &str) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/api/admin/users/{}", segment(id)))
            .await
    }

    pub async fn admin_games(&self) -> Result<Vec<Game>> {
        self.get("/api/admin/games").await
    }

    pub async fn create_game(&self, game: NewGame) -> Result<Game> {
        let mut form = reqwest::multipart::Form::new().text("name", game.name);
        if let Some(date) = game.release_date {
            form = form.text("releaseDate", date);
        }
        for (role, bytes, file_name) in game.assets {
            form = form.part(
                role.key(),
                reqwest::multipart::Part::bytes(bytes).file_name(file_name),
            );
        }
        let response = self
            .send(
                self.request(Method::POST, "/api/admin/games")
                    .multipart(form),
            )
            .await?;
        Ok(response.json().await?)
    }

    pub async fn update_game(&self, id: &str, body: &Value) -> Result<Game> {
        self.send_json(
            Method::PATCH,
            &format!("/api/admin/games/{}", segment(id)),
            body,
        )
        .await
    }

    pub async fn delete_game(&self, id: &str) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/api/admin/games/{}", segment(id)))
            .await
    }

    pub async fn game_artwork(&self, id: &str, role: GameAssetRole) -> Result<Vec<SteamGridAsset>> {
        let path = with_query(
            &format!("/api/admin/games/{}/artwork", segment(id)),
            &[("role", Some(role.key().to_owned()))],
        );
        Ok(self.get::<SteamGridArtwork>(&path).await?.assets)
    }

    pub async fn upload_game_asset(
        &self,
        id: &str,
        role: GameAssetRole,
        bytes: Vec<u8>,
        file_name: String,
    ) -> Result<Game> {
        let form = reqwest::multipart::Form::new().part(
            "file",
            reqwest::multipart::Part::bytes(bytes).file_name(file_name),
        );
        let path = format!("/api/admin/games/{}/assets/{}", segment(id), role.key());
        let response = self
            .send(self.request(Method::POST, &path).multipart(form))
            .await?;
        Ok(response.json().await?)
    }

    pub async fn admin_webhooks(&self) -> Result<Vec<AdminWebhook>> {
        self.get("/api/admin/webhooks").await
    }

    pub async fn create_webhook(&self, body: &Value) -> Result<AdminWebhook> {
        self.send_json(Method::POST, "/api/admin/webhooks", body)
            .await
    }

    pub async fn update_webhook(&self, id: &str, body: &Value) -> Result<AdminWebhook> {
        self.send_json(
            Method::PATCH,
            &format!("/api/admin/webhooks/{}", segment(id)),
            body,
        )
        .await
    }

    pub async fn delete_webhook(&self, id: &str) -> Result<()> {
        self.send_empty(
            Method::DELETE,
            &format!("/api/admin/webhooks/{}", segment(id)),
        )
        .await
    }

    pub async fn test_webhook(&self, id: &str) -> Result<WebhookTestResult> {
        let path = format!("/api/admin/webhooks/{}/test", segment(id));
        self.send_json(Method::POST, &path, &serde_json::json!({}))
            .await
    }
}
