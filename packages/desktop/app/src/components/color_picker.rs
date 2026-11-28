//! `@alloy/ui`'s `ColorPicker`: a swatch that opens a saturation and
//! brightness field, a hue rail, and optionally a `#rrggbb` field. It reads
//! any CSS color and emits opaque `#rrggbb`.

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::popover;
use crate::theme::ActivePalette;
use crate::theme::color::{self, Rgba};
use crate::ui::menu::Popup;
use crate::ui::text_field::TextField;
use crate::ui::{RADIUS_MD, RADIUS_SM, TextScale};

type ChangeHandler = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Hue in degrees; saturation and value 0–1.
#[derive(Clone, Copy, PartialEq)]
struct Hsv {
    h: f32,
    s: f32,
    v: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Field,
    Hue,
}

/// The picker's own state. The color is kept as HSV rather than derived from
/// the value each frame: grays have no hue, so re-deriving would snap the
/// hue rail back.
struct PickerState {
    popup: Popup,
    hsv: Hsv,
    /// The last value seen from outside.
    synced: String,
    drag: Option<Drag>,
    field: Bounds<Pixels>,
    hue: Bounds<Pixels>,
    hex: Entity<InputState>,
    /// The color the hex field last showed.
    hex_synced: String,
    on_change: Option<ChangeHandler>,
    _subscription: Subscription,
}

#[derive(IntoElement)]
pub struct ColorPicker {
    id: ElementId,
    value: String,
    hex_input: bool,
    on_change: Option<ChangeHandler>,
}

impl ColorPicker {
    pub fn new(id: impl Into<ElementId>, value: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            hex_input: false,
            on_change: None,
        }
    }

    /// Adds a `#rrggbb` field, for when the swatch has no text field beside it.
    pub fn hex_input(mut self) -> Self {
        self.hex_input = true;
        self
    }

    pub fn on_change(mut self, handler: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ColorPicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette().clone();
        let current = color::parse(&self.value).map(|color| color.with_alpha(1.));
        let state = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let hex = cx.new(|cx| InputState::new(window, cx));
            // Typing reports only complete colors, with or without the `#`.
            let subscription = cx.subscribe_in(
                &hex,
                window,
                |state: &mut PickerState, input, event, window, cx| {
                    let text = input
                        .read(cx)
                        .value()
                        .trim()
                        .trim_start_matches('#')
                        .to_lowercase();
                    match event {
                        InputEvent::Change
                            if text.len() == 6
                                && text.chars().all(|c| c.is_ascii_hexdigit())
                                && state.hex_synced != format!("#{text}") =>
                        {
                            if let Some(handler) = state.on_change.clone() {
                                handler(format!("#{text}"), window, cx);
                            }
                        }
                        // Leaving the field restores the current color.
                        InputEvent::Blur => {
                            let synced = state.hex_synced.clone();
                            input.update(cx, |input, cx| input.set_value(synced, window, cx));
                        }
                        _ => {}
                    }
                },
            );
            PickerState {
                popup: Popup::default(),
                hsv: current.map(rgb_to_hsv).unwrap_or(Hsv {
                    h: 0.,
                    s: 0.,
                    v: 0.,
                }),
                synced: self.value.clone(),
                drag: None,
                field: Bounds::default(),
                hue: Bounds::default(),
                hex,
                hex_synced: String::new(),
                on_change: None,
                _subscription: subscription,
            }
        });
        let hex = current.map(Rgba::hex).unwrap_or_default();
        let input = state.update(cx, |state, _| {
            state.on_change = self.on_change.clone();
            // Take a new value only when our own color doesn't already match
            // it, so our emits echoing back keep the hue.
            if state.synced != self.value {
                state.synced = self.value.clone();
                if let Some(rgb) = current
                    && rgb.hex() != hsv_to_rgb(state.hsv).hex()
                {
                    state.hsv = rgb_to_hsv(rgb);
                }
            }
            (state.hex_synced != hex).then(|| {
                state.hex_synced = hex.clone();
                state.hex.clone()
            })
        });
        if let Some(input) = input {
            input.update(cx, |input, cx| input.set_value(hex.clone(), window, cx));
        }
        let open = state.read(cx).popup.is_open();
        let swatch = current.map_or(p.foreground.opacity(0.), Rgba::hsla);
        let hover_border = p.border_strong;
        let toggle = state.clone();
        let trigger = div()
            .id(self.id.clone())
            .flex_none()
            .size(px(32.))
            .p(px(2.))
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(p.border)
            .cursor_pointer()
            .hover(move |style| style.border_color(hover_border))
            .on_click(move |_, _, cx| {
                toggle.update(cx, |state, cx| {
                    state.popup.toggle();
                    cx.notify();
                })
            })
            .child(div().size_full().rounded(px(RADIUS_SM)).bg(swatch));
        div()
            .relative()
            .flex_none()
            .child(trigger)
            .when(open, |this| {
                let dismiss = state.clone();
                this.child(popover::below_end(
                    "color-picker-popover",
                    content(&state, self.hex_input, cx),
                    move |_, cx| {
                        dismiss.update(cx, |state, cx| {
                            state.popup.dismiss();
                            cx.notify();
                        })
                    },
                ))
            })
    }
}

/// The popover: the field, the hue rail, and the hex field.
fn content(state: &Entity<PickerState>, hex_input: bool, cx: &App) -> Div {
    let picker = state.read(cx);
    let hsv = picker.hsv;
    let thumb_color = hsv_to_rgb(hsv).hsla();
    let hue = hue_color(hsv.h);
    let hue_stops = [0., 60., 120., 180., 240., 300., 360.].map(hue_color);
    popover::panel(240., cx)
        .gap_3()
        .child(
            // `SaturationField`: saturation across, brightness up.
            div()
                .id("color-field")
                .relative()
                .h_32()
                .w_full()
                .rounded(px(RADIUS_MD))
                .bg(hue)
                .cursor_crosshair()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(RADIUS_MD))
                        .bg(linear_gradient(
                            90.,
                            linear_color_stop(white(), 0.),
                            linear_color_stop(white().opacity(0.), 1.),
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(RADIUS_MD))
                        .bg(linear_gradient(
                            0.,
                            linear_color_stop(black(), 0.),
                            linear_color_stop(black().opacity(0.), 1.),
                        )),
                )
                .child(
                    thumb(thumb_color)
                        .left(relative(hsv.s))
                        .top(relative(1. - hsv.v)),
                )
                .child(tracker(state, Drag::Field))
                .on_mouse_down(MouseButton::Left, drag_start(state, Drag::Field)),
        )
        .child(
            // `HueRail`.
            div()
                .id("color-hue")
                .relative()
                .flex()
                .h_3()
                .w_full()
                .cursor_pointer()
                .children(hue_stops.windows(2).enumerate().map(|(index, pair)| {
                    div()
                        .flex_1()
                        .h_full()
                        .when(index == 0, |this| this.rounded_l_full())
                        .when(index == 5, |this| this.rounded_r_full())
                        .bg(linear_gradient(
                            90.,
                            linear_color_stop(pair[0], 0.),
                            linear_color_stop(pair[1], 1.),
                        ))
                }))
                .child(thumb(hue).left(relative(hsv.h / 360.)).top(relative(0.5)))
                .child(tracker(state, Drag::Hue))
                .on_mouse_down(MouseButton::Left, drag_start(state, Drag::Hue)),
        )
        .when(hex_input, |this| {
            this.child(div().mono().child(TextField::new(&picker.hex)))
        })
}

/// `Thumb`: a ringed dot centered on its position.
fn thumb(color: Hsla) -> Div {
    div()
        .absolute()
        .size(px(14.))
        .ml(px(-7.))
        .mt(px(-7.))
        .rounded_full()
        .border_2()
        .border_color(white())
        .bg(color)
        .shadow(vec![BoxShadow {
            color: black().opacity(0.5),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.),
            inset: false,
        }])
}

fn drag_start(
    state: &Entity<PickerState>,
    drag: Drag,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let state = state.clone();
    move |event, window, cx| {
        cx.stop_propagation();
        state.update(cx, |state, cx| {
            state.drag = Some(drag);
            cx.notify();
        });
        track(&state, drag, event.position, window, cx);
    }
}

/// Records the track's bounds and, while it's dragged, follows the pointer
/// anywhere in the window until release.
fn tracker(state: &Entity<PickerState>, drag: Drag) -> impl IntoElement {
    let bounds_state = state.clone();
    let state = state.clone();
    canvas(
        move |bounds, _, cx| {
            bounds_state.update(cx, |state, _| match drag {
                Drag::Field => state.field = bounds,
                Drag::Hue => state.hue = bounds,
            })
        },
        move |_, _, window, cx| {
            if state.read(cx).drag != Some(drag) {
                return;
            }
            let move_state = state.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && move_state.read(cx).drag == Some(drag) {
                    track(&move_state, drag, event.position, window, cx);
                }
            });
            let up_state = state.clone();
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && up_state.read(cx).drag == Some(drag) {
                    up_state.update(cx, |state, cx| {
                        state.drag = None;
                        cx.notify();
                    });
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// Moves the dragged control to the pointer and emits the new color.
fn track(
    state: &Entity<PickerState>,
    drag: Drag,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let (hex, handler) = state.update(cx, |state, cx| {
        let bounds = match drag {
            Drag::Field => state.field,
            Drag::Hue => state.hue,
        };
        let fraction = |offset: Pixels, length: Pixels| {
            (offset.as_f32() / length.as_f32().max(1.)).clamp(0., 1.)
        };
        let x = fraction(position.x - bounds.origin.x, bounds.size.width);
        let y = fraction(position.y - bounds.origin.y, bounds.size.height);
        match drag {
            Drag::Field => {
                state.hsv.s = x;
                state.hsv.v = 1. - y;
            }
            Drag::Hue => state.hsv.h = x * 360.,
        }
        cx.notify();
        (hsv_to_rgb(state.hsv).hex(), state.on_change.clone())
    });
    if let Some(handler) = handler {
        handler(hex, window, cx);
    }
}

/// The fully saturated, fully bright color of a hue.
fn hue_color(h: f32) -> Hsla {
    hsv_to_rgb(Hsv { h, s: 1., v: 1. }).hsla()
}

fn hsv_to_rgb(Hsv { h, s, v }: Hsv) -> Rgba {
    let sector = (h.rem_euclid(360.)) / 60.;
    let chroma = v * s;
    let second = chroma * (1. - (sector % 2. - 1.).abs());
    let (r, g, b) = match sector as u32 {
        0 => (chroma, second, 0.),
        1 => (second, chroma, 0.),
        2 => (0., chroma, second),
        3 => (0., second, chroma),
        4 => (second, 0., chroma),
        _ => (chroma, 0., second),
    };
    let lift = v - chroma;
    Rgba::opaque((r + lift) * 255., (g + lift) * 255., (b + lift) * 255.)
}

fn rgb_to_hsv(color: Rgba) -> Hsv {
    let (r, g, b) = (color.r / 255., color.g / 255., color.b / 255.);
    let max = r.max(g).max(b);
    let chroma = max - r.min(g).min(b);
    let h = if chroma == 0. {
        0.
    } else if max == r {
        60. * ((g - b) / chroma).rem_euclid(6.)
    } else if max == g {
        60. * ((b - r) / chroma + 2.)
    } else {
        60. * ((r - g) / chroma + 4.)
    };
    Hsv {
        h,
        s: if max == 0. { 0. } else { chroma / max },
        v: max,
    }
}
