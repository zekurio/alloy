//! `HotkeyInput`: a button that captures the next key combination pressed
//! while it listens and reports it as "Ctrl+Shift+F8", the names the
//! Windows recorder parses (`virtual_key` in its hotkeys.rs).

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::t;
use crate::theme::ActivePalette;
use crate::ui::{RADIUS_LG, RADIUS_SM, TextScale, icon, toast};

type ChangeHandler = Rc<dyn Fn(String, &mut Window, &mut App)>;

struct HotkeyState {
    focus: FocusHandle,
    listening: bool,
}

#[derive(IntoElement)]
pub struct HotkeyInput {
    id: ElementId,
    value: String,
    disabled: bool,
    on_change: ChangeHandler,
}

impl HotkeyInput {
    pub fn new(
        id: impl Into<ElementId>,
        value: String,
        on_change: impl Fn(String, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            value,
            disabled: false,
            on_change: Rc::new(on_change),
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// The recorder's name for a GPUI key, or None when it can't bind it.
/// Letters and digits come from the key itself; punctuation keeps its
/// character, as the recorder binds it by what it types.
fn key_name(key: &str) -> Option<String> {
    let named = match key {
        "backspace" => "Backspace",
        "tab" => "Tab",
        "enter" => "Enter",
        "space" => "Space",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "end" => "End",
        "home" => "Home",
        "left" => "ArrowLeft",
        "up" => "ArrowUp",
        "right" => "ArrowRight",
        "down" => "ArrowDown",
        "insert" => "Insert",
        "delete" => "Delete",
        "-" | "=" | "," | "." | "/" | ";" | "[" | "\\" | "]" | "`" => key,
        _ => {
            let mut chars = key.chars();
            return match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_alphanumeric() => Some(c.to_ascii_uppercase().into()),
                _ => key
                    .strip_prefix('f')
                    .and_then(|n| n.parse::<u8>().ok())
                    .filter(|n| (1..=24).contains(n))
                    .map(|n| format!("F{n}")),
            };
        }
    };
    Some(named.into())
}

/// `comboFromEvent`: modifiers in a fixed order, then the key.
fn combo(keystroke: &Keystroke) -> Option<String> {
    let key = key_name(&keystroke.key)?;
    let modifiers = keystroke.modifiers;
    let mut parts = Vec::new();
    for (held, name) in [
        (modifiers.control, "Ctrl"),
        (modifiers.alt, "Alt"),
        (modifiers.shift, "Shift"),
        (modifiers.platform, "Meta"),
    ] {
        if held {
            parts.push(name.to_owned());
        }
    }
    parts.push(key);
    Some(parts.join("+"))
}

impl RenderOnce for HotkeyInput {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette().clone();
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| HotkeyState {
            focus: cx.focus_handle(),
            listening: false,
        });
        let focus = state.read(cx).focus.clone();
        // Losing focus ends listening, as the web's onBlur does.
        let listening = state.read(cx).listening && focus.is_focused(window);
        let show_clear = !self.value.is_empty() && !self.disabled && !listening;
        let on_change = self.on_change.clone();
        let key_state = state.clone();
        let click_state = state.clone();
        let text = if listening {
            t("Press keys…")
        } else if self.value.is_empty() {
            t("Not set")
        } else {
            self.value.clone().into()
        };
        let hover_border = p.border_strong;
        let hover_bg = p.surface_raised;
        let danger = p.danger;
        div()
            .relative()
            .flex()
            .child(
                div()
                    .id(self.id.clone())
                    .track_focus(&focus)
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(32.))
                    .min_w(px(112.))
                    .px_3()
                    .when(show_clear, |this| this.pr(px(28.)))
                    .rounded(px(RADIUS_LG))
                    .border_1()
                    .fs_xs()
                    .medium()
                    .map(|this| {
                        if self.value.is_empty() && !listening {
                            this.text_color(p.foreground_faint)
                        } else {
                            this.mono().text_color(p.foreground)
                        }
                    })
                    .map(|this| {
                        if listening {
                            this.border_color(p.accent_border)
                                .bg(p.surface_raised)
                                .shadow(vec![BoxShadow {
                                    color: p.accent_border.opacity(0.2),
                                    offset: point(px(0.), px(0.)),
                                    blur_radius: px(0.),
                                    spread_radius: px(2.),
                                    inset: false,
                                }])
                        } else {
                            this.border_color(p.border).bg(p.input)
                        }
                    })
                    .when(self.disabled, |this| this.opacity(0.5))
                    .when(!self.disabled, |this| {
                        this.cursor_pointer()
                            .hover(move |style| style.border_color(hover_border).bg(hover_bg))
                            .on_click(move |_, window, cx| {
                                click_state.update(cx, |state, cx| {
                                    state.listening = true;
                                    state.focus.focus(window, cx);
                                    cx.notify();
                                });
                            })
                            .on_key_down(move |event, window, cx| {
                                if !key_state.read(cx).listening {
                                    return;
                                }
                                cx.stop_propagation();
                                let keystroke = &event.keystroke;
                                key_state.update(cx, |state, cx| {
                                    state.listening = false;
                                    cx.notify();
                                });
                                if keystroke.key == "escape" {
                                    return;
                                }
                                match combo(keystroke) {
                                    Some(combo) => on_change(combo, window, cx),
                                    None => {
                                        toast::error(t("This key can't be used in a shortcut."), cx)
                                    }
                                }
                            })
                    })
                    .child(text),
            )
            .when(show_clear, |this| {
                let on_change = self.on_change.clone();
                this.child(
                    div()
                        .id(SharedString::from(format!("{:?}-clear", self.id)))
                        .absolute()
                        .top(px(6.))
                        .right(px(6.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(20.))
                        .rounded(px(RADIUS_SM))
                        .text_color(p.foreground_faint)
                        .cursor_pointer()
                        .hover(move |style| style.text_color(danger))
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(t("Clear shortcut"))
                                .build(window, cx)
                        })
                        .on_click(move |_, window, cx| on_change(String::new(), window, cx))
                        .child(icon("x").size(px(12.))),
                )
            })
    }
}
