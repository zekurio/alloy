//! Endpoints for the library and the clip editor: the signed-in user's
//! uploads, game-name lookups for local captures, and the owner's media edits
//! (trim, poster, screenshot replacement).

use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

use super::*;

/// The server's page size for a user's uploads (`USER_CLIPS_PAGE_LIMIT`).
pub const USER_CLIPS_PAGE_LIMIT: u32 = 50;

/// One name resolved against the server's games (`GameNameLookupResult`).
/// Only a confidence of 1 counts as a match.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct GameNameLookupResult {
    pub name: String,
    pub game: Option<GameRef>,
    pub confidence: f64,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct GameNameLookupResponse {
    results: Vec<GameNameLookupResult>,
}

impl Api {
    /// One offset page of every clip `username` uploaded, all media kinds, in
    /// listing order (`userClipsInfiniteQueryOptions`). `sort` is `recent` or
    /// `oldest`.
    pub async fn user_clips_page(
        &self,
        username: &str,
        sort: &str,
        offset: usize,
    ) -> Result<Vec<Clip>> {
        self.get(&with_query(
            &format!("/api/users/{}/media", segment(username)),
            &[
                ("media", Some("all".into())),
                ("sort", Some(sort.into())),
                ("limit", Some(USER_CLIPS_PAGE_LIMIT.to_string())),
                ("offset", Some(offset.to_string())),
            ],
        ))
        .await
    }

    pub async fn lookup_games(&self, names: Vec<String>) -> Result<Vec<GameNameLookupResult>> {
        let response: GameNameLookupResponse = self
            .send_json(
                Method::POST,
                "/api/games/lookup",
                &json!({ "names": names }),
            )
            .await?;
        Ok(response.results)
    }

    /// Cuts the clip's stored source to the range and reprocesses it.
    pub async fn trim_clip(&self, id: &str, start_ms: u64, end_ms: u64) -> Result<Clip> {
        self.send_json(
            Method::POST,
            &format!("/api/clips/{}/trim", segment(id)),
            &json!({ "startMs": start_ms, "endMs": end_ms }),
        )
        .await
    }

    /// Publishes the source frame at `time_ms` as the clip's poster.
    pub async fn set_clip_poster(&self, id: &str, time_ms: u64) -> Result<Clip> {
        self.send_json(
            Method::POST,
            &format!("/api/clips/{}/poster", segment(id)),
            &json!({ "timeMs": time_ms }),
        )
        .await
    }

    /// Replaces a screenshot's image with an edited PNG, if the server still
    /// holds the version it was edited from.
    pub async fn update_clip_image(
        &self,
        id: &str,
        png: Vec<u8>,
        source_version: &str,
    ) -> Result<Clip> {
        let file = reqwest::multipart::Part::bytes(png)
            .file_name("screenshot.png")
            .mime_str("image/png")?;
        let form = reqwest::multipart::Form::new()
            .part("file", file)
            .text("sourceVersion", source_version.to_owned());
        let response = self
            .send(
                self.request(Method::POST, &format!("/api/clips/{}/image", segment(id)))
                    .multipart(form),
            )
            .await?;
        Ok(response.json().await?)
    }

    /// The clip's compact uncut source audio (`clipWaveformFileUrl`), for
    /// the trim bar's waveform.
    pub async fn clip_waveform(&self, id: &str, version: &str) -> Result<Vec<u8>> {
        self.clip_asset(id, "/waveform/file.m4a", Some(version))
            .await
    }

    /// The clip's stored source (`clipSourceFileUrl`), which the screenshot
    /// editor edits.
    pub async fn clip_source(&self, id: &str, version: Option<&str>) -> Result<Vec<u8>> {
        self.clip_asset(id, "/source/file", version).await
    }

    async fn clip_asset(&self, id: &str, suffix: &str, version: Option<&str>) -> Result<Vec<u8>> {
        let path = with_query(
            &format!("/api/clips/{}{suffix}", segment(id)),
            &[("v", version.map(str::to_owned))],
        );
        let response = self.send(self.request(Method::GET, &path)).await?;
        Ok(response.bytes().await?.to_vec())
    }
}
