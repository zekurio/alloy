//! Response types of the Alloy HTTP API (contract 1), mirroring
//! `@alloy/contracts`. Fields the app does not read are left out; serde
//! ignores them.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    #[default]
    Video,
    Image,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaFilter {
    All,
    #[default]
    Video,
    Image,
}

impl MediaFilter {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Video => "video",
            Self::Image => "image",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Privacy {
    #[default]
    Public,
    Unlisted,
    Private,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipStatus {
    Pending,
    Processing,
    #[default]
    Ready,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FeedSort {
    Top,
    #[default]
    Recent,
    Recommended,
}

impl FeedSort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Recent => "recent",
            Self::Recommended => "recommended",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rendition {
    pub name: String,
    pub height: u32,
    pub width: u32,
    #[serde(default)]
    pub fps: f32,
    #[serde(default)]
    pub codecs: String,
    pub version: String,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRef {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub hero_url: Option<String>,
    pub hero_blur_hash: Option<String>,
    pub grid_url: Option<String>,
    pub grid_blur_hash: Option<String>,
    pub logo_url: Option<String>,
    pub icon_url: Option<String>,
    #[serde(default)]
    pub steamgriddb_id: Option<i64>,
    #[serde(default)]
    pub release_date: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserSummary {
    pub id: String,
    pub username: String,
    pub display_name: Option<String>,
    pub image: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Clip {
    pub media_kind: MediaKind,
    pub id: String,
    pub author_id: String,
    pub title: String,
    pub description: Option<String>,
    pub game: Option<String>,
    pub game_id: Option<String>,
    pub privacy: Privacy,
    pub source_content_type: Option<String>,
    pub playback_content_type: Option<String>,
    pub source_size_bytes: Option<u64>,
    pub source_duration_ms: Option<u64>,
    pub source_version: Option<String>,
    pub waveform_version: Option<String>,
    pub renditions: Vec<Rendition>,
    pub duration_ms: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub thumb_key: Option<String>,
    pub thumb_version: Option<String>,
    pub thumb_blur_hash: Option<String>,
    pub view_count: u64,
    pub trim_start_ms: Option<u64>,
    pub trim_end_ms: Option<u64>,
    pub status: ClipStatus,
    pub encode_active: bool,
    pub encode_progress: f32,
    pub encode_stage: Option<String>,
    pub failure_reason: Option<String>,
    pub created_at: String,
    pub published_at: Option<String>,
    pub updated_at: String,
    pub author_username: String,
    pub author_display_name: Option<String>,
    pub author_image: Option<String>,
    pub game_ref: Option<GameRef>,
    pub mentions: Vec<UserSummary>,
    pub tags: Vec<String>,
}

impl Clip {
    pub fn author_name(&self) -> &str {
        self.author_display_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(&self.author_username)
    }

    pub fn game_name(&self) -> Option<&str> {
        self.game_ref
            .as_ref()
            .map(|game| game.name.as_str())
            .or(self.game.as_deref())
    }

    pub fn is_image(&self) -> bool {
        self.media_kind == MediaKind::Image
    }

    /// When the clip went public, else when it was created.
    pub fn posted_at(&self) -> &str {
        self.published_at.as_deref().unwrap_or(&self.created_at)
    }

    pub fn aspect_ratio(&self) -> f32 {
        match (self.width, self.height) {
            (Some(width), Some(height)) if width > 0 && height > 0 => width as f32 / height as f32,
            _ => 16. / 9.,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedPage {
    pub items: Vec<Clip>,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedChipGame {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub icon_url: Option<String>,
    pub logo_url: Option<String>,
    #[serde(default)]
    pub clip_count: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct FeedChips {
    pub games: Vec<FeedChipGame>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub hero_url: Option<String>,
    pub hero_blur_hash: Option<String>,
    pub grid_url: Option<String>,
    pub grid_blur_hash: Option<String>,
    pub logo_url: Option<String>,
    pub icon_url: Option<String>,
    #[serde(default)]
    pub clip_count: u64,
    #[serde(default)]
    pub steamgriddb_id: Option<i64>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub release_date: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameCreator {
    pub id: String,
    pub username: String,
    pub display_name: Option<String>,
    pub image: Option<String>,
    #[serde(default)]
    pub clip_count: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct GameCreators {
    pub creators: Vec<GameCreator>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicUser {
    pub id: String,
    pub username: String,
    pub display_name: Option<String>,
    pub image: Option<String>,
    pub banner: Option<String>,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct ProfileCounts {
    pub clips: u64,
    pub screenshots: u64,
    pub games: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct UserProfile {
    pub user: PublicUser,
    pub counts: ProfileCounts,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileViewer {
    pub is_self: bool,
    pub is_blocked: bool,
    pub is_blocked_by: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct UserProfileViewer {
    pub viewer: Option<ProfileViewer>,
    pub counts: Option<ProfileCounts>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserListRow {
    pub id: String,
    pub username: String,
    pub display_name: Option<String>,
    pub image: Option<String>,
    #[serde(default)]
    pub clip_count: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct SearchResults {
    #[serde(default)]
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub games: Vec<Game>,
    #[serde(default)]
    pub users: Vec<UserListRow>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagGames {
    pub clip_count: u64,
    pub games: Vec<Game>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageUsage {
    pub used_bytes: u64,
    pub quota_bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[default]
    User,
    Admin,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionUser {
    pub id: String,
    pub username: String,
    pub display_name: Option<String>,
    pub image: Option<String>,
    pub banner: Option<String>,
    pub role: Role,
    pub storage_quota_bytes: Option<u64>,
    pub clip_announcements_enabled: bool,
    pub theme_preferences: Option<serde_json::Value>,
    pub created_at: String,
    /// Set while the account is disabled; its owner may reactivate it.
    pub disabled_at: Option<String>,
    /// Profile fields the OIDC provider sets on each sign-in.
    pub oidc_managed: OidcManagedProfile,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct OidcManagedProfile {
    pub username: bool,
}

impl SessionUser {
    pub fn display_label(&self) -> &str {
        self.display_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(&self.username)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct SessionResponse {
    pub user: SessionUser,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadLimits {
    pub screenshot_max_bytes: u64,
    pub screenshot_max_pixels: u64,
    pub avatar_max_bytes: u64,
    pub banner_max_bytes: u64,
    pub game_asset_max_bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub product: String,
    pub version: String,
    #[serde(default)]
    pub http_contracts: Vec<u64>,
    #[serde(default)]
    pub upload_limits: Option<UploadLimits>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct AccentColors {
    pub light: Option<String>,
    pub dark: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AuthConfig {
    pub setup_required: bool,
    pub open_registrations: bool,
    pub passkey_enabled: bool,
    pub require_auth_to_browse: bool,
    pub accent_colors: Option<AccentColors>,
    /// Null unless OIDC sign-in is enabled.
    pub oidc: Option<PublicOidcConfig>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PublicOidcConfig {
    pub display_name: String,
}
