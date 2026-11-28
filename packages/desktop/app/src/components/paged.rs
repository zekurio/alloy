//! A paged list's state, the part of TanStack's `useInfiniteQuery` the
//! browse pages use: the rows loaded so far, the next page's cursor, and
//! what is in flight. Pages that land after a restart are dropped.

use std::future::Future;

use anyhow::Result;
use gpui_kit::*;

use crate::i18n::t;
use crate::runtime;
use crate::theme::ActivePalette;
use crate::ui::{RADIUS_MD, TextScale, spinner};

/// One page: its rows and the cursor of the next, if there is one.
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<String>,
}

impl From<crate::api::FeedPage> for Page<crate::api::Clip> {
    fn from(page: crate::api::FeedPage) -> Self {
        Self {
            items: page.items,
            next: page.next_cursor,
        }
    }
}

impl<T> Page<T> {
    /// An offset page: the next offset follows when it came back full.
    pub fn offset(items: Vec<T>, offset: u32, limit: u32) -> Self {
        let next = (items.len() as u32 == limit).then(|| (offset + limit).to_string());
        Self { items, next }
    }
}

/// A page to fetch: `cursor` is `None` for the first.
#[derive(Clone)]
pub struct Request {
    generation: u64,
    pub cursor: Option<String>,
}

impl Request {
    /// The cursor as an offset, for offset-paged endpoints.
    pub fn offset(&self) -> u32 {
        self.cursor
            .as_deref()
            .and_then(|cursor| cursor.parse().ok())
            .unwrap_or(0)
    }
}

pub struct Paged<T> {
    pub rows: Vec<T>,
    cursor: Option<String>,
    pub has_more: bool,
    /// The first page is in flight.
    pub loading: bool,
    pub loading_more: bool,
    /// The rows belong to the previous filter and stay on screen until the
    /// first page of the new one lands (`keepPreviousData`).
    pub stale: bool,
    pub error: Option<String>,
    /// The first page is refetching behind the rows on screen.
    refreshing: bool,
    generation: u64,
}

impl<T> Default for Paged<T> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            cursor: None,
            has_more: true,
            loading: true,
            loading_more: false,
            stale: false,
            error: None,
            refreshing: false,
            generation: 0,
        }
    }
}

impl<T> Paged<T> {
    /// Starts over from the first page, keeping the old rows on screen when
    /// `keep` is set.
    pub fn restart(&mut self, keep: bool) -> Request {
        self.generation += 1;
        if keep {
            self.stale = !self.rows.is_empty();
        } else {
            self.rows.clear();
            self.stale = false;
        }
        self.cursor = None;
        self.has_more = true;
        self.loading = true;
        self.loading_more = false;
        self.refreshing = false;
        self.error = None;
        Request {
            generation: self.generation,
            cursor: None,
        }
    }

    /// Refetches the first page after clips changed elsewhere
    /// (`invalidateClipCaches`), keeping the rows on screen until it lands.
    pub fn refresh(&mut self) -> Request {
        self.generation += 1;
        self.loading_more = false;
        self.refreshing = true;
        Request {
            generation: self.generation,
            cursor: None,
        }
    }

    /// Claims the next page, unless one is in flight or none is left.
    pub fn next(&mut self) -> Option<Request> {
        if self.loading
            || self.loading_more
            || self.refreshing
            || !self.has_more
            || self.error.is_some()
        {
            return None;
        }
        self.loading_more = true;
        Some(Request {
            generation: self.generation,
            cursor: self.cursor.clone(),
        })
    }

    /// Retries the page that failed.
    pub fn retry(&mut self) -> Option<Request> {
        if self.rows.is_empty() && !self.stale {
            return Some(self.restart(false));
        }
        self.error = None;
        self.next()
    }

    /// Lands a page; false when it is stale.
    fn land(&mut self, request: &Request, result: Result<Page<T>>) -> bool {
        if request.generation != self.generation {
            return false;
        }
        let first = request.cursor.is_none();
        self.loading = false;
        self.loading_more = false;
        self.refreshing = false;
        match result {
            Ok(page) => {
                if first {
                    self.rows.clear();
                }
                self.stale = false;
                self.rows.extend(page.items);
                self.has_more = page.next.is_some();
                self.cursor = page.next;
                self.error = None;
            }
            Err(error) => {
                // A failed refresh keeps its rows; only the previous filter's
                // placeholder rows go.
                if first && self.stale {
                    self.rows.clear();
                    self.stale = false;
                }
                self.error = Some(error.to_string());
            }
        }
        true
    }
}

/// Fetches `request` with `fetch` on tokio and lands it in the list `list`
/// picks out of the view.
pub fn spawn_page<V: 'static, T: Send + 'static>(
    request: Request,
    fetch: impl Future<Output = Result<Page<T>>> + Send + 'static,
    list: fn(&mut V) -> &mut Paged<T>,
    cx: &mut Context<V>,
) {
    let task = runtime::io(fetch);
    cx.spawn(async move |this, cx| {
        let result = task.await;
        this.update(cx, |view, cx| {
            if list(view).land(&request, result) {
                cx.notify();
            }
        })
        .ok();
    })
    .detach();
}

/// Whether a scroll region is within the web's 800 px sentinel margin of
/// its end, so the next page should load.
pub fn near_end(scroll: &ScrollHandle) -> bool {
    scroll.max_offset().y + scroll.offset().y < px(800.)
}

/// The spot under an infinite list (`FeedSentinelStatus`): a spinner while
/// a page loads, or a retry link after one failed.
pub fn sentinel<T>(
    list: &Paged<T>,
    on_retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Option<Div> {
    let has_rows = !list.rows.is_empty();
    let failed = list.error.is_some() && has_rows;
    if !(list.has_more || list.loading_more || list.stale || failed) {
        return None;
    }
    let p = cx.palette();
    let content = if (list.loading_more || list.stale) && has_rows {
        Some(spinner(12., p.foreground_faint).into_any_element())
    } else if failed {
        let hover = p.accent_soft;
        Some(
            div()
                .id("sentinel-retry")
                .px(px(8.))
                .py(px(4.))
                .rounded(px(RADIUS_MD))
                .fs_xs()
                .medium()
                .text_color(p.accent)
                .cursor_pointer()
                .hover(move |style| style.bg(hover))
                .on_click(on_retry)
                .child(t("Retry").to_uppercase())
                .into_any_element(),
        )
    } else {
        None
    };
    Some(
        div()
            .mt(px(24.))
            .flex()
            .min_h(px(24.))
            .items_center()
            .justify_center()
            .children(content),
    )
}
