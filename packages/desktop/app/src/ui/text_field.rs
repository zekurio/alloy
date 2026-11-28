//! `@alloy/ui`'s `Input`: gpui-component's editing engine inside the web
//! app's field chrome (`fieldControlClassName`).

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{RADIUS_LG, TextScale};
use crate::theme::ActivePalette;

#[derive(IntoElement)]
pub struct TextField {
    state: Entity<InputState>,
    prefix: Option<AnyElement>,
    suffix: Option<AnyElement>,
    disabled: bool,
    invalid: bool,
    height: f32,
    mono: bool,
    text_right: bool,
}

impl TextField {
    pub fn new(state: &Entity<InputState>) -> Self {
        Self {
            state: state.clone(),
            prefix: None,
            suffix: None,
            disabled: false,
            invalid: false,
            height: 32.,
            mono: false,
            text_right: false,
        }
    }

    pub fn prefix(mut self, element: impl IntoElement) -> Self {
        self.prefix = Some(element.into_any_element());
        self
    }

    pub fn suffix(mut self, element: impl IntoElement) -> Self {
        self.suffix = Some(element.into_any_element());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// `font-mono`, for codes such as hex colors.
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }

    /// `text-right`, for numbers beside a unit.
    pub fn text_right(mut self) -> Self {
        self.text_right = true;
        self
    }
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette().clone();
        let focus = self.state.read(cx).focus_handle(cx);
        let focused = focus.is_focused(window);
        let (border, bg) = if self.invalid {
            (p.danger, p.danger_soft)
        } else if focused {
            (p.accent_border, p.surface_raised)
        } else {
            (p.border, p.input)
        };
        let hover_border = p.border_strong;
        let hover_bg = p.surface_raised;
        // The chrome pads the text as the web's field does (`px-3`, or
        // `pl-2`/`pr-2` beside an addon), so the editor adds none.
        // `sm:text-sm`, which also wins over a `text-xs` class at desktop
        // width. The editor sizes its text from rem unless told.
        let input = Input::new(&self.state)
            .appearance(false)
            .disabled(self.disabled)
            .px(px(0.))
            .text_size(px(13.))
            .when(self.text_right, |input| input.text_right());
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .w_full()
            .h(px(self.height))
            .pl(px(if self.prefix.is_some() { 8. } else { 12. }))
            .pr(px(if self.suffix.is_some() { 8. } else { 12. }))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(p.foreground)
            .fs_sm()
            .when(self.mono, |this| this.font_family(crate::theme::FONT_MONO))
            .when(!focused && !self.invalid && !self.disabled, |this| {
                this.hover(move |style| style.border_color(hover_border).bg(hover_bg))
            })
            .when(focused && !self.invalid, |this| {
                this.shadow(vec![BoxShadow {
                    color: p.accent_border.opacity(0.2),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(2.),
                    inset: true,
                }])
            })
            .when(self.disabled, |this| this.opacity(0.5))
            // The padding around the text belongs to the field, as in a
            // browser's input.
            .when(!self.disabled, |this| {
                this.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    focus.focus(window, cx)
                })
            })
            .when_some(self.prefix, |this, prefix| this.child(prefix))
            .child(div().flex_1().min_w_0().child(input))
            .when_some(self.suffix, |this, suffix| this.child(suffix))
    }
}
