//! The app's pages and the back/forward history between them, mirroring the
//! web app's routes.

use crate::api::MediaFilter;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProfileTab {
    #[default]
    Clips,
    Screenshots,
    Games,
    All,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// `/`: the clips feed.
    Home,
    /// `/screenshots`.
    Screenshots,
    /// `/games`.
    Games,
    /// `/games/$gameId`.
    Game { slug: String, media: MediaFilter },
    /// `/library`.
    Library,
    /// `/library/$captureId`: the clip editor for a local capture.
    LibraryCapture { id: String },
    /// `/library/clips/$clipId`: the clip editor for an uploaded clip.
    LibraryClip { id: String },
    /// `/u/$username`.
    Profile { username: String, tab: ProfileTab },
    /// `/tags/$tag`.
    Tag { tag: String },
}

impl Route {
    /// Which rail item is highlighted (`use-nav-flags.ts`).
    pub fn nav(&self) -> Option<Nav> {
        match self {
            Route::Home => Some(Nav::Clips),
            Route::Screenshots => Some(Nav::Screenshots),
            Route::Games | Route::Game { .. } => Some(Nav::Games),
            Route::Library | Route::LibraryCapture { .. } | Route::LibraryClip { .. } => {
                Some(Nav::Library)
            }
            Route::Profile { .. } | Route::Tag { .. } => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Clips,
    Screenshots,
    Games,
    Library,
}

/// A browser-style history: navigating drops everything ahead of the
/// current entry.
pub struct History {
    entries: Vec<Route>,
    index: usize,
}

impl History {
    pub fn new(route: Route) -> Self {
        Self {
            entries: vec![route],
            index: 0,
        }
    }

    pub fn current(&self) -> &Route {
        &self.entries[self.index]
    }

    pub fn push(&mut self, route: Route) {
        if *self.current() == route {
            return;
        }
        self.entries.truncate(self.index + 1);
        self.entries.push(route);
        self.index += 1;
    }

    pub fn replace(&mut self, route: Route) {
        self.entries[self.index] = route;
    }

    pub fn can_go_back(&self) -> bool {
        self.index > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.index + 1 < self.entries.len()
    }

    pub fn back(&mut self) -> bool {
        if self.can_go_back() {
            self.index -= 1;
            true
        } else {
            false
        }
    }

    pub fn forward(&mut self) -> bool {
        if self.can_go_forward() {
            self.index += 1;
            true
        } else {
            false
        }
    }
}
