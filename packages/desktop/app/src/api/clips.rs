//! Endpoints for the clip viewer: recommendations, admin media actions, and
//! the clip's share link.

use super::*;

/// The game slug clips without a game share under (`UNCATEGORISED_GAME_SLUG`).
const UNCATEGORISED_GAME_SLUG: &str = "uncategorised";

impl Api {
    /// The videos beside a clip (`recommendedClipsQueryOptions`).
    pub async fn recommendations(&self, clip_id: &str) -> Result<FeedPage> {
        self.feed(FeedQuery {
            media: MediaFilter::Video,
            sort: FeedSort::Recommended,
            exclude_clip_id: Some(clip_id.to_owned()),
            limit: Some(8),
            ..FeedQuery::default()
        })
        .await
    }

    /// Queues a fresh encode of a ready or failed clip.
    pub async fn re_encode(&self, id: &str) -> Result<Clip> {
        let path = format!("/api/clips/{}/re-encode", segment(id));
        let response = self.send(self.request(Method::POST, &path)).await?;
        Ok(response.json().await?)
    }

    /// Posts the clip to the announcement webhooks again (admins only).
    pub async fn reannounce(&self, id: &str) -> Result<()> {
        self.send_empty(
            Method::POST,
            &format!("/api/clips/{}/reannounce", segment(id)),
        )
        .await
    }

    /// The clip's public page on the server (`clipShareUrl`).
    pub fn clip_share_url(&self, clip: &Clip) -> String {
        let game = clip
            .game_ref
            .as_ref()
            .map_or(UNCATEGORISED_GAME_SLUG, |game| game.slug.as_str());
        self.url(&format!(
            "/games/{}/clips/{}",
            segment(game),
            segment(&clip.id)
        ))
        .to_string()
    }
}
