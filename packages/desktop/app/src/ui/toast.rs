//! Toasts (`@alloy/ui/lib/toast` with the `Toaster` from `sonner.tsx`):
//! short notices stacked at the window's bottom right, above dialogs, each
//! closing after a few seconds or from its corner button. Action outcomes
//! that the user doesn't need to act on in place report here.

use std::time::Duration;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{ActivePalette, Appearance};
use crate::ui::{RADIUS_MD, TextScale, icon_sized};

/// Sonner's default lifetime.
const DURATION: Duration = Duration::from_secs(4);
const VISIBLE: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Success,
    Info,
    Error,
}

/// One toast; show it with [`Toast::show`] or the shorthands below.
pub struct Toast {
    kind: Kind,
    title: SharedString,
    description: Option<SharedString>,
    duration: Duration,
    key: Option<SharedString>,
}

impl Toast {
    pub fn new(kind: Kind, title: impl Into<SharedString>) -> Self {
        Self {
            kind,
            title: title.into(),
            description: None,
            duration: DURATION,
            key: None,
        }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }

    /// Sonner's `id`: a toast with the same key replaces this one in place
    /// instead of stacking.
    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn show(self, cx: &mut App) {
        let toasts = cx.default_global::<Toasts>();
        let id = toasts.next_id;
        toasts.next_id += 1;
        let duration = self.duration;
        let existing = self.key.as_ref().and_then(|key| {
            toasts
                .items
                .iter()
                .position(|(_, toast)| toast.key.as_ref() == Some(key))
        });
        // The replaced toast's timer finds nothing under its old id.
        match existing {
            Some(index) => toasts.items[index] = (id, self),
            None => toasts.items.push((id, self)),
        }
        cx.refresh_windows();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(duration).await;
            cx.update(|cx| dismiss(id, cx));
        })
        .detach();
    }
}

pub fn success(title: impl Into<SharedString>, cx: &mut App) {
    Toast::new(Kind::Success, title).show(cx);
}

pub fn error(title: impl Into<SharedString>, cx: &mut App) {
    Toast::new(Kind::Error, title).show(cx);
}

#[derive(Default)]
struct Toasts {
    items: Vec<(u64, Toast)>,
    next_id: u64,
}

impl Global for Toasts {}

fn dismiss(id: u64, cx: &mut App) {
    let toasts = cx.default_global::<Toasts>();
    let before = toasts.items.len();
    toasts.items.retain(|(item, _)| *item != id);
    if toasts.items.len() != before {
        cx.refresh_windows();
    }
}

/// The toast stack, drawn by the root view above the dialog layer. The
/// newest toast sits at the bottom; sonner's collapsed stack is shown
/// expanded.
pub fn layer(cx: &App) -> impl IntoElement {
    let Some(toasts) = cx
        .try_global::<Toasts>()
        .filter(|toasts| !toasts.items.is_empty())
    else {
        return div();
    };
    let skip = toasts.items.len().saturating_sub(VISIBLE);
    div()
        .absolute()
        .right(px(24.))
        .bottom(px(24.))
        .w(px(380.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .children(
            toasts.items[skip..]
                .iter()
                .map(|(id, toast)| card(*id, toast, cx)),
        )
}

/// `.alloy-toast`: the status icon beside the title and description, and
/// the round dismiss button hanging off the top-right corner.
fn card(id: u64, toast: &Toast, cx: &App) -> impl IntoElement {
    let p = cx.palette();
    let (glyph, color) = match toast.kind {
        Kind::Success => ("circle-check", p.success),
        Kind::Info => ("info", p.accent),
        Kind::Error => ("octagon-x", p.danger),
    };
    let shadow = BoxShadow {
        color: black().opacity(match p.appearance {
            Appearance::Dark => 0.5,
            Appearance::Light => 0.1,
        }),
        offset: point(px(0.), px(4.)),
        blur_radius: px(12.),
        spread_radius: px(-2.),
        inset: false,
    };
    let close_hover_border = p.border_emphasis;
    let close_hover_fg = p.foreground;
    let close_hover_bg = p.input;
    div()
        .id(("toast", id))
        .relative()
        .flex()
        .items_start()
        .gap(px(10.))
        .w_full()
        .px(px(14.))
        .py(px(12.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.border)
        .bg(p.surface_raised)
        .shadow(vec![shadow.clone()])
        .occlude()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(px(20.))
                // The title's line box, so the glyph sits on its baseline.
                .h(px(14. * 1.2))
                .child(icon_sized(glyph, 16., color)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .fs_base()
                        .line_height(px(14. * 1.2))
                        .semibold()
                        .text_color(p.foreground)
                        .line_clamp(3)
                        .child(toast.title.clone()),
                )
                .when_some(toast.description.clone(), |this, description| {
                    this.child(
                        div()
                            .fs_base()
                            .line_height(px(14. * 1.5))
                            .text_color(p.foreground_dim)
                            .line_clamp(4)
                            .child(description),
                    )
                }),
        )
        .child(
            div()
                .id(("toast-close", id))
                .absolute()
                .top(px(-7.))
                .right(px(-7.))
                .flex()
                .items_center()
                .justify_center()
                .size(px(20.))
                .rounded_full()
                .border_1()
                .border_color(p.border_strong)
                .bg(p.surface_raised)
                .text_color(p.foreground_muted)
                .shadow(vec![shadow])
                .cursor_pointer()
                .hover(move |style| {
                    style
                        .border_color(close_hover_border)
                        .bg(close_hover_bg)
                        .text_color(close_hover_fg)
                })
                .on_click(move |_, _, cx| dismiss(id, cx))
                .child(crate::ui::icon("x").size(px(12.))),
        )
}
