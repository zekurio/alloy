//! Form controls from `@alloy/ui`: Switch, Checkbox, Slider, Select, the
//! Field label/description/error stack, SettingRows, Badge, Callout, and
//! Progress. All are stateless; the owning view keeps the value.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::menu::{Menu, MenuEntry};
use super::{RADIUS_LG, RADIUS_MD, TextScale, icon, icon_sized};
use crate::i18n::t;
use crate::theme::{ActivePalette, Palette};

type ChangeHandler<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// A 36×20 pill toggle (28×16 when `small`).
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    checked: bool,
    disabled: bool,
    small: bool,
    on_change: Option<ChangeHandler<bool>>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            disabled: false,
            small: false,
            on_change: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette().clone();
        let (width, height, thumb) = if self.small {
            (28., 16., 12.)
        } else {
            (36., 20., 16.)
        };
        let travel = width - thumb - 4.;
        let checked = self.checked;
        div()
            .id(self.id)
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .rounded_full()
            .bg(if checked { p.accent } else { p.border })
            .when(self.disabled, |this| this.opacity(0.5))
            .when(!self.disabled, |this| this.cursor_pointer())
            .child(
                div()
                    .absolute()
                    .top(px((height - thumb) / 2.))
                    .left(px(2. + if checked { travel } else { 0. }))
                    .size(px(thumb))
                    .rounded_full()
                    .bg(if checked {
                        p.accent_foreground
                    } else {
                        p.foreground_muted
                    }),
            )
            .when_some(
                self.on_change.filter(|_| !self.disabled),
                |this, handler| this.on_click(move |_, window, cx| handler(!checked, window, cx)),
            )
    }
}

/// A 16px square checkbox, optionally with a label to its right.
#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    disabled: bool,
    label: Option<SharedString>,
    on_change: Option<ChangeHandler<bool>>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            disabled: false,
            label: None,
            on_change: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette().clone();
        let checked = self.checked;
        div()
            .id(self.id)
            .flex()
            .items_center()
            .gap(px(8.))
            .when(self.disabled, |this| this.opacity(0.5))
            .when(!self.disabled, |this| this.cursor_pointer())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(16.))
                    .rounded(px(4.))
                    .border_1()
                    .map(|this| {
                        if checked {
                            this.border_color(p.accent).bg(p.accent).child(icon_sized(
                                "check",
                                14.,
                                p.accent_foreground,
                            ))
                        } else {
                            this.border_color(p.neutral_500).bg(p.input.opacity(0.3))
                        }
                    }),
            )
            .when_some(self.label, |this, label| {
                this.child(div().fs_sm().medium().text_color(p.foreground).child(label))
            })
            .when_some(
                self.on_change.filter(|_| !self.disabled),
                |this, handler| this.on_click(move |_, window, cx| handler(!checked, window, cx)),
            )
    }
}

/// Whether a [`Slider`] is being dragged, kept across frames by element id.
#[derive(Default)]
struct SliderState {
    dragging: bool,
    bounds: Bounds<Pixels>,
}

/// A horizontal slider: a 4px track (6px when `touch`) with an accent fill
/// and a 10px thumb. `on_change` fires while dragging; `on_commit` once on
/// release.
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    disabled: bool,
    touch: bool,
    track_color: Option<Hsla>,
    on_change: Option<ChangeHandler<f32>>,
    on_commit: Option<ChangeHandler<f32>>,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>, value: f32) -> Self {
        Self {
            id: id.into(),
            value,
            min: 0.,
            max: 100.,
            step: 1.,
            disabled: false,
            touch: false,
            track_color: None,
            on_change: None,
            on_commit: None,
        }
    }

    pub fn range(mut self, min: f32, max: f32) -> Self {
        self.min = min;
        self.max = max;
        self
    }

    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn touch(mut self) -> Self {
        self.touch = true;
        self
    }

    pub fn on_change(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    pub fn on_commit(mut self, handler: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_commit = Some(Rc::new(handler));
        self
    }
}

fn slider_value(position: Pixels, bounds: Bounds<Pixels>, min: f32, max: f32, step: f32) -> f32 {
    let width = bounds.size.width.as_f32().max(1.);
    let fraction = ((position - bounds.origin.x).as_f32() / width).clamp(0., 1.);
    let raw = min + fraction * (max - min);
    let stepped = if step > 0. {
        (raw / step).round() * step
    } else {
        raw
    };
    stepped.clamp(min, max)
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette().clone();
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| SliderState::default());
        let span = (self.max - self.min).max(f32::EPSILON);
        let fraction = ((self.value - self.min) / span).clamp(0., 1.);
        let thumb = if self.touch { 16. } else { 10. };
        let height = if self.touch { 36. } else { 16. };
        let track_height = if self.touch { 6. } else { 4. };
        let (min, max, step) = (self.min, self.max, self.step);
        let disabled = self.disabled;
        let dragging = state.read(cx).dragging;
        let accent = p.accent;
        let ring = p.accent_soft;
        let on_change = self.on_change;
        let on_commit = self.on_commit;
        let thumb_ring = move |style: StyleRefinement| {
            style.shadow(vec![BoxShadow {
                color: ring,
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(4.),
                inset: false,
            }])
        };
        div()
            .id(self.id)
            .relative()
            .flex()
            .items_center()
            .w_full()
            .h(px(height))
            .when(disabled, |this| this.opacity(0.5))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(track_height))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(self.track_color.unwrap_or(gpui_kit::white().opacity(0.2)))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .bottom_0()
                            .w(relative(fraction))
                            .bg(accent),
                    ),
            )
            .child(
                // thumbAlignment="edge": the thumb stays inside the track.
                div().absolute().inset_0().child(
                    div()
                        .absolute()
                        .top(px((height - thumb) / 2.))
                        .left(relative(fraction))
                        .ml(px(-thumb * fraction))
                        .size(px(thumb))
                        .rounded_full()
                        .bg(accent)
                        .when(dragging, |this| {
                            this.map(|this| {
                                let mut this = this;
                                *this.style() = thumb_ring(this.style().clone());
                                this
                            })
                        })
                        .when(!disabled, |this| this.hover(thumb_ring)),
                ),
            )
            .child({
                let state = state.clone();
                let on_change = on_change.clone();
                let on_commit = on_commit.clone();
                canvas(
                    {
                        let state = state.clone();
                        move |bounds, _, cx| state.update(cx, |state, _| state.bounds = bounds)
                    },
                    move |_, _, window, _| {
                        if disabled || !dragging {
                            return;
                        }
                        // While dragging, follow the pointer anywhere in the
                        // window and commit on release.
                        let move_state = state.clone();
                        let on_change = on_change.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble || !move_state.read(cx).dragging {
                                return;
                            }
                            let bounds = move_state.read(cx).bounds;
                            if let Some(handler) = &on_change {
                                handler(
                                    slider_value(event.position.x, bounds, min, max, step),
                                    window,
                                    cx,
                                );
                            }
                        });
                        let up_state = state.clone();
                        let on_commit = on_commit.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble || !up_state.read(cx).dragging {
                                return;
                            }
                            let bounds = up_state.read(cx).bounds;
                            up_state.update(cx, |state, cx| {
                                state.dragging = false;
                                cx.notify();
                            });
                            if let Some(handler) = &on_commit {
                                handler(
                                    slider_value(event.position.x, bounds, min, max, step),
                                    window,
                                    cx,
                                );
                            }
                        });
                    },
                )
                .absolute()
                .inset_0()
            })
            .when(!disabled, move |this| {
                this.cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        cx.stop_propagation();
                        let bounds = state.read(cx).bounds;
                        state.update(cx, |state, cx| {
                            state.dragging = true;
                            cx.notify();
                        });
                        if let Some(handler) = &on_change {
                            handler(
                                slider_value(event.position.x, bounds, min, max, step),
                                window,
                                cx,
                            );
                        }
                    })
            })
    }
}

/// One choice in a [`Select`].
pub struct SelectOption<K> {
    pub value: K,
    pub label: SharedString,
    pub disabled: bool,
}

impl<K> SelectOption<K> {
    pub fn new(value: K, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: label.into(),
            disabled: false,
        }
    }
}

/// A dropdown select: a field-styled trigger with a chevron, and a menu of
/// options with a check on the current one. The caller keeps `open` (a
/// [`super::menu::Popup`]) and toggles it from `on_toggle`.
#[derive(IntoElement)]
pub struct Select<K: Clone + PartialEq + 'static> {
    id: ElementId,
    value: Option<K>,
    options: Vec<SelectOption<K>>,
    placeholder: SharedString,
    open: bool,
    disabled: bool,
    width: Option<Length>,
    on_toggle: Option<super::Callback>,
    on_dismiss: Option<super::Callback>,
    on_select: Option<ChangeHandler<K>>,
}

impl<K: Clone + PartialEq + 'static> Select<K> {
    pub fn new(id: impl Into<ElementId>, value: Option<K>, open: bool) -> Self {
        Self {
            id: id.into(),
            value,
            options: Vec::new(),
            placeholder: t("Select…"),
            open,
            disabled: false,
            width: None,
            on_toggle: None,
            on_dismiss: None,
            on_select: None,
        }
    }

    pub fn options(mut self, options: impl IntoIterator<Item = SelectOption<K>>) -> Self {
        self.options = options.into_iter().collect();
        self
    }

    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The trigger width; it fits its label by default.
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = Some(width.into());
        self
    }

    pub fn on_toggle(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }

    pub fn on_select(mut self, handler: impl Fn(K, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl<K: Clone + PartialEq + 'static> RenderOnce for Select<K> {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette().clone();
        let current = self
            .options
            .iter()
            .find(|option| Some(&option.value) == self.value.as_ref());
        let label = current.map(|option| option.label.clone());
        let has_value = label.is_some();
        let hover_border = p.border_strong;
        let hover_bg = p.surface_raised;
        let open = self.open;
        let menu_id = SharedString::from(format!("{:?}-menu", self.id));
        div()
            .relative()
            .when_some(self.width, |this, width| this.w(width))
            .child(
                div()
                    .id(self.id)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    // `h-8` at desktop width, in both sizes.
                    .h(px(32.))
                    .pl(px(12.))
                    .pr(px(10.))
                    .rounded(px(RADIUS_LG))
                    .border_1()
                    .border_color(if open { p.accent_border } else { p.border })
                    .bg(if open { p.surface_raised } else { p.input })
                    .fs_sm()
                    .whitespace_nowrap()
                    .text_color(if has_value {
                        p.foreground
                    } else {
                        p.foreground_dim
                    })
                    .when(self.disabled, |this| this.opacity(0.5))
                    .when(!self.disabled, |this| {
                        this.cursor_pointer()
                            .hover(move |style| style.border_color(hover_border).bg(hover_bg))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(px(6.))
                            .overflow_hidden()
                            .child(div().truncate().child(label.unwrap_or(self.placeholder))),
                    )
                    .child(icon_sized("chevron-down", 16., p.foreground_dim))
                    .when_some(
                        self.on_toggle.filter(|_| !self.disabled),
                        |this, handler| this.on_click(move |_, window, cx| handler(window, cx)),
                    ),
            )
            .when(open, |this| {
                let on_dismiss = self.on_dismiss.clone();
                let on_select = self.on_select.clone();
                let value = self.value.clone();
                this.child(
                    Menu::new(menu_id, move |window, cx| {
                        if let Some(handler) = &on_dismiss {
                            handler(window, cx);
                        }
                    })
                    .align(super::menu::MenuAlign::Start)
                    .min_width(144.)
                    .entries(self.options.into_iter().enumerate().map(|(index, option)| {
                        let on_select = on_select.clone();
                        let chosen = option.value.clone();
                        MenuEntry::item(
                            format!("select-option-{index}"),
                            option.label,
                            move |window, cx| {
                                if let Some(handler) = &on_select {
                                    handler(chosen.clone(), window, cx);
                                }
                            },
                        )
                        .checked(Some(&option.value) == value.as_ref())
                        .disabled(option.disabled)
                    })),
                )
            })
    }
}

/// `FieldLabel`: 14px medium label, with a `*` when required.
pub fn field_label(text: impl Into<SharedString>, required: bool, cx: &App) -> Div {
    let p = cx.palette().clone();
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .fs_sm()
        .line_height(px(16.))
        .medium()
        .text_color(p.foreground)
        .child(text.into())
        .when(required, |this| {
            this.child(
                div()
                    .text_size(px(14.))
                    .line_height(px(14.))
                    .semibold()
                    .text_color(p.foreground_muted)
                    .child("*"),
            )
        })
}

/// `FieldDescription`.
pub fn field_description(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .fs_xs()
        .text_color(cx.palette().foreground_muted)
        .child(text.into())
}

/// `FieldError`.
pub fn field_error(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .fs_xs()
        .text_color(cx.palette().danger)
        .child(text.into())
}

/// `Field`: label, control, then description or error, 8px apart.
pub fn field(
    label: impl Into<SharedString>,
    required: bool,
    control: impl IntoElement,
    description: Option<SharedString>,
    error: Option<SharedString>,
    cx: &App,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .w_full()
        .child(field_label(label, required, cx))
        .child(control)
        .map(|this| match (error, description) {
            (Some(error), _) => this.child(field_error(error, cx)),
            (None, Some(description)) => this.child(field_description(description, cx)),
            (None, None) => this,
        })
}

/// `SettingRows`: rows separated by hairlines, without padding at the edges.
pub fn setting_rows(rows: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    let border = cx.palette().border;
    let rows: Vec<AnyElement> = rows.into_iter().collect();
    let count = rows.len();
    div()
        .flex()
        .flex_col()
        .children(rows.into_iter().enumerate().map(move |(index, row)| {
            div()
                .when(index + 1 < count, |this| {
                    this.border_b_1().border_color(border).pb(px(16.))
                })
                .when(index > 0, |this| this.pt(px(16.)))
                .child(row)
        }))
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Neutral,
    Accent,
    Info,
    Warning,
    Danger,
}

/// `Badge`: a 20px tag.
pub fn badge(text: impl Into<SharedString>, tone: Tone, cx: &App) -> Div {
    let p = cx.palette().clone();
    let (border, bg, fg) = match tone {
        Tone::Neutral | Tone::Info => (p.border, p.surface_raised, p.foreground_muted),
        Tone::Accent => (p.accent_border, p.accent_soft, p.accent),
        Tone::Danger => (p.danger.opacity(0.4), p.danger_soft, p.danger),
        Tone::Warning => (p.warning.opacity(0.4), p.warning_soft, p.warning),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(20.))
        .px(px(8.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .fs_xs()
        .medium()
        .whitespace_nowrap()
        .child(text.into())
}

/// `Callout`: an inline notice with an optional leading icon.
pub fn callout(tone: Tone, icon_name: Option<&str>, content: impl IntoElement, cx: &App) -> Div {
    let p = cx.palette().clone();
    let (border, bg, fg) = match tone {
        Tone::Neutral | Tone::Accent => {
            (p.border, p.surface_raised.opacity(0.4), p.foreground_muted)
        }
        Tone::Info => (p.info.opacity(0.3), p.info_soft, p.foreground),
        Tone::Warning => (p.warning.opacity(0.3), p.warning_soft, p.warning),
        Tone::Danger => (p.danger.opacity(0.4), p.danger_soft, p.danger),
    };
    div()
        .flex()
        .items_start()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(RADIUS_MD))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .fs_sm()
        .when_some(icon_name, |this, name| {
            this.child(div().mt(px(2.)).child(icon(name).size(px(16.))))
        })
        .child(div().flex_1().min_w_0().child(content))
}

/// `Progress`: a 3px track with an accent fill; `value` is 0–1.
pub fn progress(value: f32, cx: &App) -> Div {
    let p = cx.palette();
    progress_toned(value, p.accent, p)
}

/// A [`progress`] bar whose indicator takes a status color.
pub fn progress_toned(value: f32, indicator: Hsla, p: &Palette) -> Div {
    div()
        .relative()
        .w_full()
        .h(px(3.))
        .rounded_full()
        .overflow_hidden()
        .bg(p.border)
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(relative(value.clamp(0., 1.)))
                .bg(indicator),
        )
}
