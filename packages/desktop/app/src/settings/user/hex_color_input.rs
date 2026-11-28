//! `HexColorInput`: a `#rrggbb` text field beside a color picker. Typing
//! reports only complete colors; leaving the field keeps whatever CSS color
//! it holds as hex and otherwise restores the value.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;

use crate::components::color_picker::ColorPicker;
use crate::theme::custom::normalize_color;
use crate::ui::text_field::TextField;

pub enum HexColorEvent {
    /// A complete `#rrggbb`, lowercase.
    Change(String),
}

pub struct HexColorInput {
    input: Entity<InputState>,
    /// The value from outside, last synced into the field.
    value: String,
    _subscription: Subscription,
}

impl EventEmitter<HexColorEvent> for HexColorInput {}

impl HexColorInput {
    pub fn new(value: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(value.to_owned(), window, cx);
            state
        });
        let subscription = cx.subscribe_in(&input, window, Self::on_input);
        Self {
            input,
            value: value.to_owned(),
            _subscription: subscription,
        }
    }

    /// A new value from outside (a picker, a regenerated palette) replaces
    /// whatever is typed.
    pub fn set_value(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.value == value {
            return;
        }
        self.value = value.to_owned();
        self.input.update(cx, |input, cx| {
            input.set_value(value.to_owned(), window, cx)
        });
        cx.notify();
    }

    fn on_input(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let draft = input.read(cx).value().trim().to_lowercase();
                if is_hex(&draft) {
                    cx.emit(HexColorEvent::Change(draft));
                }
            }
            InputEvent::Blur => {
                let committed = normalize_color(&input.read(cx).value());
                if let Some(color) = &committed {
                    cx.emit(HexColorEvent::Change(color.clone()));
                }
                let shown = committed.unwrap_or_else(|| self.value.clone());
                input.update(cx, |input, cx| input.set_value(shown, window, cx));
            }
            _ => {}
        }
    }

    /// The picker moved: shows its color in the field and reports it.
    fn picked(&mut self, color: String, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(color.clone(), window, cx));
        cx.emit(HexColorEvent::Change(color));
    }
}

fn is_hex(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].chars().all(|c| c.is_ascii_hexdigit())
}

impl Render for HexColorInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.weak_entity();
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(TextField::new(&self.input).mono()),
            )
            .child(
                ColorPicker::new(("hex-color-picker", cx.entity_id()), self.value.clone())
                    .on_change(move |color, window, cx| {
                        view.update(cx, |this, cx| this.picked(color, window, cx))
                            .ok();
                    }),
            )
    }
}
