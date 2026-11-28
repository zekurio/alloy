//! The Alloy HTTP API client. Requests carry the session as the
//! `alloy_session` cookie, the way the browser sends it, and absorb the
//! renewals the server sets. Every method runs on tokio (see
//! [`crate::runtime::io`]).

pub mod account;
pub mod admin;
pub mod browse;
pub mod clips;
pub mod library;
pub mod models;
pub mod upload;

use std::sync::{Arc, RwLock};
use std::time::Duration;

use anyhow::{Result, anyhow};
use reqwest::{Method, RequestBuilder, Response, StatusCode, header};
use serde::Serialize;
use serde::de::DeserializeOwned;
use url::Url;

pub use models::*;

pub const SESSION_COOKIE: &str = "alloy_session";

/// An error response, with the server's message when it sent one.
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}

/// Whether `error` is the server saying the session is gone.
pub fn is_unauthorized(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ApiError>()
        .is_some_and(|error| error.status == StatusCode::UNAUTHORIZED)
}

type TokenListener = Arc<dyn Fn(Option<(String, i64)>) + Send + Sync>;

#[derive(Clone)]
pub struct Api {
    inner: Arc<Inner>,
}

struct Inner {
    origin: Url,
    http: reqwest::Client,
    token: RwLock<Option<String>>,
    /// Told about renewed or cleared tokens, so they can be saved.
    on_token: RwLock<Option<TokenListener>>,
}

impl Api {
    pub fn new(origin: Url, token: Option<String>) -> Result<Self> {
        alloy_desktop::server::install_crypto_provider();
        let http = reqwest::Client::builder()
            .user_agent(format!(
                "Alloy-Desktop/{} ({}; {})",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH
            ))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(8))
            .build()?;
        Ok(Self {
            inner: Arc::new(Inner {
                origin,
                http,
                token: RwLock::new(token),
                on_token: RwLock::new(None),
            }),
        })
    }

    pub fn origin(&self) -> &Url {
        &self.inner.origin
    }

    /// The origin without a trailing slash, as saved-server lists show it.
    pub fn origin_string(&self) -> String {
        self.inner.origin.as_str().trim_end_matches('/').to_owned()
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.inner.http
    }

    pub fn set_token_listener(
        &self,
        listener: impl Fn(Option<(String, i64)>) + Send + Sync + 'static,
    ) {
        *self.inner.on_token.write().expect("token listener lock") = Some(Arc::new(listener));
    }

    /// The `Cookie` header value for requests outside this client, such as
    /// mpv's media requests and clip downloads.
    pub fn cookie(&self) -> Option<String> {
        self.inner
            .token
            .read()
            .expect("token lock")
            .as_ref()
            .map(|token| format!("{SESSION_COOKIE}={token}"))
    }

    /// Absolute URL of a server path such as `/api/feed?limit=2`.
    pub fn url(&self, path: &str) -> Url {
        self.inner
            .origin
            .join(path)
            .unwrap_or_else(|_| self.inner.origin.clone())
    }

    /// Absolute URL of a path the server returned, which may already be
    /// absolute (an external image host).
    pub fn resolve(&self, path: &str) -> String {
        if path.starts_with("http://") || path.starts_with("https://") {
            path.to_owned()
        } else {
            self.url(path).to_string()
        }
    }

    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let url = self.url(path);
        let mut request = self.inner.http.request(method.clone(), url);
        if let Some(cookie) = self.cookie() {
            request = request.header(header::COOKIE, cookie);
        }
        if method != Method::GET && method != Method::HEAD {
            // The server checks the Origin of state-changing requests.
            request = request.header(header::ORIGIN, self.origin_string());
        }
        request
    }

    /// Sends `request`, absorbs session renewals, and turns error statuses
    /// into [`ApiError`]s.
    pub async fn send(&self, request: RequestBuilder) -> Result<Response> {
        let response = request.send().await.map_err(|error| {
            log::warn!("Request failed: {error}");
            anyhow!("Could not reach the Alloy server.")
        })?;
        self.absorb_cookies(&response);
        if response.status().is_success() {
            return Ok(response);
        }
        Err(error_from(response).await.into())
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let response = self
            .send(
                self.request(Method::GET, path)
                    .header(header::ACCEPT, "application/json"),
            )
            .await?;
        Ok(response.json().await?)
    }

    pub async fn send_json<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &B,
    ) -> Result<T> {
        let response = self.send(self.request(method, path).json(body)).await?;
        Ok(response.json().await?)
    }

    pub async fn send_empty(&self, method: Method, path: &str) -> Result<()> {
        self.send(self.request(method, path)).await?;
        Ok(())
    }

    fn absorb_cookies(&self, response: &Response) {
        for value in response.headers().get_all(header::SET_COOKIE) {
            let Ok(value) = value.to_str() else { continue };
            let mut parts = value.split(';').map(str::trim);
            let Some((name, token)) = parts.next().and_then(|pair| pair.split_once('=')) else {
                continue;
            };
            if name != SESSION_COOKIE {
                continue;
            }
            let mut expires = None;
            let mut cleared = token.is_empty();
            for attribute in parts {
                let lower = attribute.to_ascii_lowercase();
                if let Some(age) = lower.strip_prefix("max-age=") {
                    match age.parse::<i64>() {
                        Ok(age) if age <= 0 => cleared = true,
                        Ok(age) => expires = Some(now() + age),
                        Err(_) => {}
                    }
                } else if let Some(date) =
                    attribute.get(8..).filter(|_| lower.starts_with("expires="))
                    && let Ok(date) = time::OffsetDateTime::parse(
                        date,
                        &time::format_description::well_known::Rfc2822,
                    )
                {
                    expires = expires.or(Some(date.unix_timestamp()));
                }
            }
            let update = if cleared {
                None
            } else {
                Some((
                    token.to_owned(),
                    expires.unwrap_or_else(|| now() + 30 * 24 * 3600),
                ))
            };
            *self.inner.token.write().expect("token lock") =
                update.as_ref().map(|(token, _)| token.clone());
            if let Some(listener) = self
                .inner
                .on_token
                .read()
                .expect("token listener lock")
                .clone()
            {
                listener(update);
            }
        }
    }

    pub fn clear_token(&self) {
        *self.inner.token.write().expect("token lock") = None;
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

async fn error_from(response: Response) -> ApiError {
    let status = response.status();
    let fallback = format!(
        "{} {}",
        status.as_u16(),
        status.canonical_reason().unwrap_or("")
    );
    let message = response
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|body| error_text(body.get("error")).or_else(|| error_text(body.get("message"))))
        .unwrap_or(fallback);
    ApiError { status, message }
}

fn error_text(value: Option<&serde_json::Value>) -> Option<String> {
    let value = value?;
    if let Some(text) = value.as_str() {
        let text = text.trim();
        return (!text.is_empty()).then(|| text.to_owned());
    }
    if let Some(message) = value.get("message").and_then(|message| message.as_str()) {
        let message = message.trim();
        if !message.is_empty() {
            return Some(message.to_owned());
        }
    }
    value
        .get("issues")?
        .as_array()?
        .iter()
        .find_map(|issue| issue.get("message")?.as_str().map(str::to_owned))
}

/// Appends `key=value` pairs, skipping absent values.
pub fn with_query(path: &str, pairs: &[(&str, Option<String>)]) -> String {
    let mut out = path.to_owned();
    let mut first = !path.contains('?');
    for (key, value) in pairs {
        let Some(value) = value else { continue };
        out.push(if first { '?' } else { '&' });
        first = false;
        out.push_str(key);
        out.push('=');
        out.push_str(&url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>());
    }
    out
}

pub fn segment(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

#[derive(Clone, Debug, Default)]
pub struct FeedQuery {
    pub media: MediaFilter,
    pub sort: FeedSort,
    pub game_id: Option<String>,
    pub author_id: Option<String>,
    pub exclude_clip_id: Option<String>,
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

impl Api {
    pub async fn session(&self) -> Result<Option<SessionResponse>> {
        let response = self
            .send(
                self.request(Method::GET, "/api/auth/session")
                    .header(header::ACCEPT, "application/json"),
            )
            .await?;
        let value: serde_json::Value = response.json().await?;
        if value.is_null() || value.get("user").is_none_or(|user| user.is_null()) {
            return Ok(None);
        }
        Ok(Some(serde_json::from_value(value)?))
    }

    pub async fn sign_out(&self) -> Result<()> {
        let result = self.send_empty(Method::POST, "/api/auth/sign-out").await;
        // A failed sign-out keeps the session (`completeSignOutFlow`).
        if result.is_ok() {
            self.clear_token();
        }
        result
    }

    pub async fn server_info(&self) -> Result<ServerInfo> {
        self.get("/api/server-info").await
    }

    pub async fn auth_config(&self) -> Result<AuthConfig> {
        self.get("/api/auth-config").await
    }

    pub async fn feed(&self, query: FeedQuery) -> Result<FeedPage> {
        let filter = if query.game_id.is_some() {
            "game"
        } else {
            "all"
        };
        let path = with_query(
            "/api/feed",
            &[
                ("filter", Some(filter.into())),
                ("media", Some(query.media.as_str().into())),
                ("sort", Some(query.sort.as_str().into())),
                ("gameId", query.game_id),
                ("authorId", query.author_id),
                ("excludeClipId", query.exclude_clip_id),
                ("limit", query.limit.map(|limit| limit.to_string())),
                ("cursor", query.cursor),
            ],
        );
        self.get(&path).await
    }

    pub async fn feed_chips(&self, media: MediaFilter) -> Result<FeedChips> {
        self.get(&with_query(
            "/api/feed/chips",
            &[("media", Some(media.as_str().into()))],
        ))
        .await
    }

    pub async fn clip(&self, id: &str) -> Result<Clip> {
        self.get(&format!("/api/clips/{}", segment(id))).await
    }

    pub async fn record_view(&self, id: &str) -> Result<()> {
        self.send_empty(Method::POST, &format!("/api/clips/{}/view", segment(id)))
            .await
    }

    pub async fn delete_clip(&self, id: &str) -> Result<()> {
        self.send_empty(Method::DELETE, &format!("/api/clips/{}", segment(id)))
            .await
    }

    pub async fn update_clip(&self, id: &str, body: &serde_json::Value) -> Result<Clip> {
        self.send_json(Method::PATCH, &format!("/api/clips/{}", segment(id)), body)
            .await
    }

    pub async fn games(&self, media: MediaFilter, limit: u32, offset: u32) -> Result<Vec<Game>> {
        self.get(&with_query(
            "/api/games",
            &[
                ("limit", Some(limit.to_string())),
                ("offset", Some(offset.to_string())),
                ("media", Some(media.as_str().into())),
            ],
        ))
        .await
    }

    pub async fn game(&self, slug: &str, media: MediaFilter) -> Result<Game> {
        self.get(&with_query(
            &format!("/api/games/{}", segment(slug)),
            &[("media", Some(media.as_str().into()))],
        ))
        .await
    }

    pub async fn game_creators(&self, slug: &str, media: MediaFilter) -> Result<GameCreators> {
        self.get(&with_query(
            &format!("/api/games/{}/creators", segment(slug)),
            &[("media", Some(media.as_str().into()))],
        ))
        .await
    }

    pub async fn user(&self, username: &str) -> Result<UserProfile> {
        self.get(&format!("/api/users/{}", segment(username))).await
    }

    pub async fn user_viewer(&self, username: &str) -> Result<UserProfileViewer> {
        self.get(&format!("/api/users/{}/viewer", segment(username)))
            .await
    }

    pub async fn storage(&self) -> Result<StorageUsage> {
        self.get("/api/users/me/storage").await
    }

    pub async fn search(&self, query: &str, limit: u32) -> Result<SearchResults> {
        self.get(&with_query(
            "/api/search",
            &[
                ("q", Some(query.into())),
                ("limit", Some(limit.to_string())),
            ],
        ))
        .await
    }

    pub async fn tag_games(&self, tag: &str) -> Result<TagGames> {
        self.get(&format!("/api/tags/{}/games", segment(tag))).await
    }
}

/// Thumbnail widths the server keeps beside each clip's poster.
#[derive(Clone, Copy, Debug)]
pub enum ThumbWidth {
    W320 = 320,
    W640 = 640,
    W1280 = 1280,
}

impl Api {
    pub fn clip_thumbnail_url(&self, clip: &Clip, width: ThumbWidth) -> String {
        let path = with_query(
            &format!("/api/clips/{}/thumbnail", segment(&clip.id)),
            &[
                ("v", clip.thumb_version.clone()),
                ("w", Some((width as u32).to_string())),
            ],
        );
        self.url(&path).to_string()
    }

    fn versioned_asset(&self, clip_id: &str, suffix: &str, version: Option<&str>) -> String {
        let path = with_query(
            &format!("/api/clips/{}{suffix}", segment(clip_id)),
            &[("v", version.map(str::to_owned))],
        );
        self.url(&path).to_string()
    }

    pub fn clip_source_url(&self, clip: &Clip) -> String {
        self.versioned_asset(&clip.id, "/source/file", clip.source_version.as_deref())
    }

    pub fn clip_rendition_url(&self, clip: &Clip, rendition: &Rendition) -> String {
        self.versioned_asset(
            &clip.id,
            &format!("/rendition/{}/file.mp4", segment(&rendition.name)),
            Some(&rendition.version),
        )
    }
}
