//! Endpoints for the games, game, profile, tag, and search pages that need
//! more than the shared client offers: profile media and games with paging,
//! tag clip pages, and unblocking.

use super::*;

/// The profile clip sorts (`ProfileClipSort`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProfileSort {
    #[default]
    Recent,
    Oldest,
    Views,
}

impl ProfileSort {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Recent => "recent",
            Self::Oldest => "oldest",
            Self::Views => "views",
        }
    }
}

/// One offset page of a user's uploads (`ProfileMediaParams`).
#[derive(Clone, Debug, Default)]
pub struct UserMediaQuery {
    pub media: MediaFilter,
    pub sort: ProfileSort,
    /// A game slug.
    pub game: Option<String>,
    pub limit: u32,
    pub offset: u32,
}

impl Api {
    pub async fn user_media(&self, username: &str, query: &UserMediaQuery) -> Result<Vec<Clip>> {
        self.get(&with_query(
            &format!("/api/users/{}/media", segment(username)),
            &[
                ("media", Some(query.media.as_str().into())),
                ("sort", Some(query.sort.as_str().into())),
                ("game", query.game.clone()),
                ("limit", Some(query.limit.to_string())),
                ("offset", Some(query.offset.to_string())),
            ],
        ))
        .await
    }

    /// The games a user has posted in, most recent first (`ProfileGameRow`).
    pub async fn user_games(&self, username: &str, limit: u32, offset: u32) -> Result<Vec<Game>> {
        self.get(&with_query(
            &format!("/api/users/{}/games", segment(username)),
            &[
                ("limit", Some(limit.to_string())),
                ("offset", Some(offset.to_string())),
            ],
        ))
        .await
    }

    pub async fn unblock_user(&self, username: &str) -> Result<()> {
        self.send_empty(
            Method::DELETE,
            &format!("/api/users/{}/block", segment(username)),
        )
        .await
    }

    /// A page of a tag's public clips; the server sorts by `top` or `recent`.
    pub async fn tag_clips(
        &self,
        tag: &str,
        sort: FeedSort,
        game_id: Option<String>,
        limit: u32,
        cursor: Option<String>,
    ) -> Result<FeedPage> {
        self.get(&with_query(
            &format!("/api/tags/{}/clips", segment(tag)),
            &[
                ("sort", Some(sort.as_str().into())),
                ("gameId", game_id),
                ("limit", Some(limit.to_string())),
                ("cursor", cursor),
            ],
        ))
        .await
    }
}

/// Whether `error` is the server saying the thing doesn't exist.
pub fn is_not_found(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ApiError>()
        .is_some_and(|error| error.status == StatusCode::NOT_FOUND)
}
