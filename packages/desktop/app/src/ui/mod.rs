//! Alloy's UI primitives: the web app's button, chip, key cap, avatar, and
//! type scale, drawn with GPUI so they match `@alloy/ui` pixel for pixel.

pub mod controls;
pub mod dialog;
pub mod menu;
pub mod smooth_scroll;
pub mod text_field;
pub mod toast;

use std::rc::Rc;

use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::format::stable_hue;
use crate::images;
use crate::theme::{ActivePalette, FONT_MONO, Palette, color};

/// The web app's type scale (`--text-*` in `globals.css`).
pub trait TextScale: Styled + Sized {
    fn fs_2xs(self) -> Self {
        self.text_size(px(11.)).line_height(px(12.))
    }
    fn fs_xs(self) -> Self {
        self.text_size(px(12.)).line_height(px(16.))
    }
    fn fs_sm(self) -> Self {
        self.text_size(px(13.)).line_height(px(16.))
    }
    fn fs_base(self) -> Self {
        self.text_size(px(14.)).line_height(px(20.))
    }
    fn fs_lg(self) -> Self {
        self.text_size(px(18.)).line_height(px(24.))
    }
    fn fs_xl(self) -> Self {
        self.text_size(px(22.)).line_height(px(28.))
    }
    fn fs_2xl(self) -> Self {
        self.text_size(px(30.)).line_height(px(36.))
    }
    fn fs_3xl(self) -> Self {
        self.text_size(px(38.)).line_height(px(44.))
    }
    fn medium(self) -> Self {
        self.font_weight(FontWeight::MEDIUM)
    }
    fn semibold(self) -> Self {
        self.font_weight(FontWeight::SEMIBOLD)
    }
    fn bold(self) -> Self {
        self.font_weight(FontWeight::BOLD)
    }
    fn mono(self) -> Self {
        self.font_family(FONT_MONO)
    }
}

impl<T: Styled> TextScale for T {}

/// The radii of `globals.css`.
pub const RADIUS_SM: f32 = 4.;
pub const RADIUS_MD: f32 = 6.;
pub const RADIUS_LG: f32 = 8.;
/// `--app-content-padding`.
pub const CONTENT_PADDING: f32 = 12.;
/// `--header-h` and `--sidebar-rail`.
pub const HEADER_HEIGHT: f32 = 52.;
pub const RAIL_WIDTH: f32 = 52.;

/// A lucide icon, drawn in the text color it inherits (hover included).
pub fn icon(name: &str) -> Icon {
    Icon::default().path(SharedString::from(format!("icons/{name}.svg")))
}

/// A lucide icon at `size` px in `color`.
pub fn icon_sized(name: &str, size: f32, color: impl Into<Hsla>) -> Icon {
    icon(name).size(px(size)).text_color(color.into())
}

pub fn spinner(size: f32, color: Hsla) -> impl IntoElement {
    icon_sized("loader-circle", size, color).with_animation(
        "spinner",
        Animation::new(std::time::Duration::from_millis(800)).repeat(),
        |icon, delta| icon.rotate(percentage(delta)),
    )
}

/// `· ` between metadata.
pub fn meta_separator(color: Hsla) -> Div {
    div().flex_none().text_color(color).child("·")
}

pub type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
/// A callback with no event of its own: a menu toggle, a dismiss, a pick.
pub type Callback = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    #[default]
    Primary,
    Secondary,
    Outline,
    Ghost,
    AccentOutline,
    Danger,
    Destructive,
    /// An outline or secondary button inside a dialog footer, drawn as quiet
    /// text so the primary action is the only filled control.
    Quiet,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonSize {
    #[default]
    Default,
    Sm,
    Lg,
    Icon,
    IconXs,
    IconSm,
}

/// `@alloy/ui`'s `Button`.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    variant: ButtonVariant,
    size: ButtonSize,
    icon: Option<SharedString>,
    icon_size: Option<f32>,
    trailing_icon: Option<SharedString>,
    label: Option<SharedString>,
    disabled: bool,
    loading: bool,
    busy: bool,
    full_width: bool,
    justify_start: bool,
    tooltip: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            variant: ButtonVariant::Primary,
            size: ButtonSize::Default,
            icon: None,
            icon_size: None,
            trailing_icon: None,
            label: None,
            disabled: false,
            loading: false,
            busy: false,
            full_width: false,
            justify_start: false,
            tooltip: None,
            on_click: None,
        }
    }

    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }
    pub fn primary(self) -> Self {
        self.variant(ButtonVariant::Primary)
    }
    pub fn secondary(self) -> Self {
        self.variant(ButtonVariant::Secondary)
    }
    pub fn outline(self) -> Self {
        self.variant(ButtonVariant::Outline)
    }
    pub fn ghost(self) -> Self {
        self.variant(ButtonVariant::Ghost)
    }
    pub fn danger(self) -> Self {
        self.variant(ButtonVariant::Danger)
    }
    pub fn destructive(self) -> Self {
        self.variant(ButtonVariant::Destructive)
    }
    pub fn quiet(self) -> Self {
        self.variant(ButtonVariant::Quiet)
    }
    pub fn accent_outline(self) -> Self {
        self.variant(ButtonVariant::AccentOutline)
    }
    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }
    pub fn small(self) -> Self {
        self.size(ButtonSize::Sm)
    }
    pub fn large(self) -> Self {
        self.size(ButtonSize::Lg)
    }
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = Some(size);
        self
    }
    pub fn trailing_icon(mut self, name: impl Into<SharedString>) -> Self {
        self.trailing_icon = Some(name.into());
        self
    }
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }
    /// Disabled without dimming, as a `FeedbackButton` is while its action
    /// is pending or has just succeeded.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
    pub fn full_width(mut self) -> Self {
        self.full_width = true;
        self
    }
    pub fn justify_start(mut self) -> Self {
        self.justify_start = true;
        self
    }
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

struct ButtonColors {
    bg: Hsla,
    border: Hsla,
    fg: Hsla,
    hover_bg: Hsla,
    hover_border: Hsla,
    hover_fg: Hsla,
    active_bg: Hsla,
}

fn button_colors(variant: ButtonVariant, icon_only: bool, p: &Palette) -> ButtonColors {
    let transparent = gpui_kit::transparent_black();
    let danger_mix = |amount: f32| {
        let mut color = p.danger;
        color.a *= amount;
        color
    };
    let darken = |color: Hsla, amount: f32| color.blend(gpui_kit::black().opacity(amount));
    let mut colors = match variant {
        ButtonVariant::Primary => ButtonColors {
            bg: p.accent,
            border: p.accent,
            fg: p.accent_foreground,
            hover_bg: p.accent_hover,
            hover_border: p.accent_hover,
            hover_fg: p.accent_foreground,
            active_bg: p.accent_active,
        },
        ButtonVariant::Secondary => ButtonColors {
            bg: p.surface_raised,
            border: p.border,
            fg: p.foreground,
            hover_bg: p.surface_raised.blend(p.input.opacity(0.5)),
            hover_border: p.border_strong,
            hover_fg: p.foreground,
            active_bg: p.input,
        },
        ButtonVariant::Outline => ButtonColors {
            bg: transparent,
            border: p.border_strong,
            fg: p.foreground,
            hover_bg: transparent,
            hover_border: p.accent_border,
            hover_fg: p.accent,
            active_bg: transparent,
        },
        ButtonVariant::Ghost => ButtonColors {
            bg: transparent,
            border: transparent,
            fg: p.foreground_muted,
            hover_bg: p.surface_raised,
            hover_border: transparent,
            hover_fg: p.foreground,
            active_bg: p.surface_raised,
        },
        ButtonVariant::AccentOutline => ButtonColors {
            bg: p.accent_soft,
            border: p.accent_border,
            fg: p.accent,
            hover_bg: p.accent.opacity(0.22),
            hover_border: p.accent_border,
            hover_fg: p.accent,
            active_bg: p.accent.opacity(0.22),
        },
        ButtonVariant::Danger => ButtonColors {
            bg: transparent,
            border: danger_mix(0.4),
            fg: p.danger,
            hover_bg: danger_mix(0.14),
            hover_border: danger_mix(0.4),
            hover_fg: p.danger,
            active_bg: danger_mix(0.14),
        },
        ButtonVariant::Destructive => ButtonColors {
            bg: p.danger,
            border: p.danger,
            fg: gpui_kit::white(),
            hover_bg: darken(p.danger, 0.15),
            hover_border: darken(p.danger, 0.15),
            hover_fg: gpui_kit::white(),
            active_bg: darken(p.danger, 0.22),
        },
        ButtonVariant::Quiet => ButtonColors {
            bg: transparent,
            border: transparent,
            fg: p.foreground_muted,
            hover_bg: p.surface_raised,
            hover_border: transparent,
            hover_fg: p.foreground,
            active_bg: p.surface_raised,
        },
    };
    if variant == ButtonVariant::Ghost && icon_only {
        colors.hover_bg = transparent;
        colors.active_bg = transparent;
    }
    colors
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette().clone();
        let icon_only = matches!(
            self.size,
            ButtonSize::Icon | ButtonSize::IconXs | ButtonSize::IconSm
        );
        let colors = button_colors(self.variant, icon_only, &p);
        let icon_px = self.icon_size.unwrap_or(14.);
        let (height, padding_x) = match self.size {
            ButtonSize::Default => (32., 16.),
            ButtonSize::Sm => (28., 14.),
            ButtonSize::Lg => (36., 20.),
            ButtonSize::Icon => (32., 0.),
            ButtonSize::IconXs => (20., 0.),
            ButtonSize::IconSm => (24., 0.),
        };
        let disabled = self.disabled || self.loading || self.busy;
        let fg = colors.fg;
        let hover_fg = colors.hover_fg;
        let mut button = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .when(!self.justify_start, |this| this.justify_center())
            .gap(px(8.))
            .h(px(height))
            .when(icon_only, |this| this.w(px(height)))
            .px(px(padding_x))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(colors.border)
            .bg(colors.bg)
            .text_color(fg)
            .font_weight(FontWeight::SEMIBOLD)
            .map(|this| match self.size {
                ButtonSize::Sm => this.fs_xs(),
                ButtonSize::Lg => this.text_size(px(15.)).line_height(px(20.)),
                _ => this.fs_sm(),
            })
            .whitespace_nowrap()
            .when(self.full_width, |this| this.w_full())
            .when(disabled && !self.busy, |this| this.opacity(0.4))
            .when(!disabled, |this| {
                this.cursor_pointer()
                    .hover(|style| {
                        style
                            .bg(colors.hover_bg)
                            .border_color(colors.hover_border)
                            .text_color(hover_fg)
                    })
                    .active(|style| style.bg(colors.active_bg))
            });
        if self.loading {
            button = button.child(spinner(icon_px, fg));
        } else if let Some(name) = &self.icon {
            button = button.child(icon(name).size(px(icon_px)));
        }
        if let Some(label) = self.label {
            button = button.child(label);
        }
        if let Some(name) = &self.trailing_icon {
            button = button.child(icon(name).size(px(icon_px)));
        }
        if let Some(tooltip) = self.tooltip {
            button = button.tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
            });
        }
        if let (Some(handler), false) = (self.on_click, disabled) {
            button = button.on_click(move |event, window, cx| handler(event, window, cx));
        }
        button
    }
}

/// `@alloy/ui`'s `Chip`: a filter toggle.
pub fn chip(id: impl Into<ElementId>, active: bool, cx: &App) -> Stateful<Div> {
    let p = cx.palette();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap_2()
        .h(px(32.))
        .px(px(10.))
        .rounded(px(RADIUS_LG))
        .border_1()
        .fs_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .cursor_pointer()
        .map(|this| {
            if active {
                this.border_color(p.accent_border)
                    .bg(p.accent_soft)
                    .text_color(p.accent)
            } else {
                let hover_border = p.border_strong;
                let hover_fg = p.foreground;
                this.border_color(p.border)
                    .bg(p.surface_raised)
                    .text_color(p.foreground_muted)
                    .hover(move |style| style.border_color(hover_border).text_color(hover_fg))
            }
        })
}

/// `@alloy/ui`'s `Kbd`.
pub fn kbd(text: impl Into<SharedString>, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(20.))
        .min_w(px(20.))
        .px_1()
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(p.border)
        .bg(p.surface_raised)
        .mono()
        .fs_2xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.foreground_muted)
        .child(text.into())
}

/// The pastel tint the web derives per user (`pastelAvatarColors`).
pub fn avatar_colors(seed: &str) -> (Hsla, Hsla) {
    let hue = stable_hue(if seed.is_empty() { "user" } else { seed });
    let bg = color::color_or(&format!("oklch(0.82 0.08 {hue})"), "#ccc");
    let fg = color::color_or(&format!("oklch(0.24 0.09 {hue})"), "#333");
    (bg.hsla(), fg.hsla())
}

/// The gradient behind a profile without a banner (`pastelBannerGradient`).
pub fn banner_gradient(seed: &str) -> Background {
    let hue = stable_hue(if seed.is_empty() { "banner" } else { seed });
    let from = color::color_or(&format!("oklch(0.78 0.075 {hue})"), "#999");
    let to = color::color_or(&format!("oklch(0.34 0.04 {})", (hue + 92) % 360), "#333");
    linear_gradient(
        135.,
        linear_color_stop(from.hsla(), 0.),
        linear_color_stop(to.hsla(), 1.),
    )
}

/// A user's avatar: their image, else a person glyph on their tint.
pub fn avatar(seed: &str, image: Option<&str>, size: f32, cx: &mut App) -> Div {
    let (bg, fg) = avatar_colors(seed);
    let loaded = image.and_then(|url| images::remote(url, cx));
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded_full()
        .overflow_hidden()
        .bg(bg)
        .map(|this| match loaded {
            Some(image) => this.child(
                img(image)
                    .size_full()
                    .rounded_full()
                    .object_fit(ObjectFit::Cover),
            ),
            None => this.child(icon_sized("user", (size * 0.55).round(), fg)),
        })
}

/// A remote image filling its parent, over its blurhash while it loads.
/// GPUI clips children to a rectangle, so images round their own corners:
/// pass the container's `radius`.
pub fn remote_image(
    url: Option<&str>,
    blurhash: Option<&str>,
    fit: ObjectFit,
    radius: f32,
    cx: &mut App,
) -> Div {
    let loaded = url.and_then(|url| images::remote(url, cx));
    let placeholder = blurhash.and_then(|hash| images::blurhash(hash, cx));
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .when_some(placeholder.filter(|_| loaded.is_none()), |this, image| {
            this.child(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(px(radius))
                    .object_fit(ObjectFit::Fill),
            )
        })
        .when_some(loaded, |this, image| {
            this.child(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(px(radius))
                    .object_fit(fit),
            )
        })
}

/// A game's square icon, or its initial on a tinted tile.
pub fn game_icon(name: &str, url: Option<&str>, size: f32, cx: &mut App) -> Div {
    let loaded = url.and_then(|url| images::remote(url, cx));
    let p = cx.palette().clone();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(RADIUS_SM))
        .overflow_hidden()
        .map(|this| match loaded {
            Some(image) => this.child(
                img(image)
                    .size_full()
                    .rounded(px(RADIUS_SM))
                    .object_fit(ObjectFit::Cover),
            ),
            None => {
                let (bg, fg) = avatar_colors(name);
                this.bg(bg).text_color(fg).text_size(px(size * 0.6)).child(
                    name.chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_default(),
                )
            }
        })
        .when(url.is_none(), |this| this.border_1().border_color(p.border))
}

pub fn separator(cx: &App) -> Div {
    div().h(px(1.)).w_full().bg(cx.palette().border)
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum EmptySize {
    Sm,
    #[default]
    Md,
    Lg,
}

impl EmptySize {
    fn padding(self) -> f32 {
        match self {
            Self::Sm => 32.,
            Self::Md => 48.,
            Self::Lg => 80.,
        }
    }

    fn face(self) -> f32 {
        match self {
            Self::Sm => 24.,
            Self::Md => 36.,
            Self::Lg => 48.,
        }
    }
}

fn empty_layout(
    media: AnyElement,
    title: SharedString,
    hint: Option<SharedString>,
    action: Option<AnyElement>,
    size: EmptySize,
    cx: &App,
) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .flex_col()
        .flex_1()
        .w_full()
        .min_w_0()
        .items_center()
        .justify_center()
        .gap_4()
        .px_6()
        .py(px(size.padding()))
        .text_center()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .max_w(px(384.))
                .child(div().mb_2().child(media))
                .child(
                    div()
                        .fs_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.foreground)
                        .child(title),
                )
                .when_some(hint, |this, hint| {
                    this.child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(21.))
                            .text_color(p.foreground_muted)
                            .child(hint),
                    )
                }),
        )
        .when_some(action, |this, action| this.child(action))
}

/// A functional empty or error state with an icon tile (`EmptyState`).
pub fn empty_state(
    icon_name: &str,
    title: impl Into<SharedString>,
    hint: Option<SharedString>,
    cx: &App,
) -> Div {
    empty_state_with(icon_name, title, hint, None, EmptySize::Md, cx)
}

pub fn empty_state_with(
    icon_name: &str,
    title: impl Into<SharedString>,
    hint: Option<SharedString>,
    action: Option<AnyElement>,
    size: EmptySize,
    cx: &App,
) -> Div {
    let p = cx.palette();
    let media = div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(40.))
        .rounded(px(RADIUS_LG))
        .bg(p.surface_raised)
        .text_color(p.foreground)
        .child(icon(icon_name).size(px(20.)))
        .into_any_element();
    empty_layout(media, title.into(), hint, action, size, cx)
}

const KAOMOJI: [&str; 7] = [
    "(◞‸◟；)",
    "( • ᴖ • ｡)",
    "( ;´ - `;)",
    "(｡•́︿•̀｡)",
    "(⊙_☉)",
    "(｡•́︵•̀｡)",
    "(；￣Д￣)",
];

/// The empty state social surfaces use: a kaomoji picked by `seed`
/// (`ContentEmptyState`).
pub fn content_empty_state(
    seed: &str,
    title: impl Into<SharedString>,
    hint: Option<SharedString>,
    size: EmptySize,
    cx: &App,
) -> Div {
    let mut hash: u32 = 0;
    for unit in seed.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(unit as u32);
    }
    let face = KAOMOJI[hash as usize % KAOMOJI.len()];
    let media = div()
        .mono()
        .text_size(px(size.face()))
        .line_height(px(size.face()))
        .whitespace_nowrap()
        .text_color(cx.palette().foreground_faint)
        .child(face)
        .into_any_element();
    empty_layout(media, title.into(), hint, None, size, cx)
}
