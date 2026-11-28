//! `@alloy/ui`'s dropdown menu: a floating panel anchored to its trigger.
//! The owning view keeps whether it is open and closes it from
//! `on_dismiss`, which fires on a click outside the panel or on an item.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{RADIUS_MD, TextScale, icon};
use crate::theme::ActivePalette;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

pub enum MenuEntry {
    Item {
        id: SharedString,
        icon: Option<SharedString>,
        label: SharedString,
        destructive: bool,
        checked: bool,
        disabled: bool,
        /// Drawn as a `SelectItem`: foreground text, highlighted in the
        /// accent.
        option: bool,
        handler: Handler,
    },
    Separator,
    Custom(AnyElement),
}

impl MenuEntry {
    pub fn item(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        handler: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self::Item {
            id: id.into(),
            icon: None,
            label: label.into(),
            destructive: false,
            checked: false,
            disabled: false,
            option: false,
            handler: Rc::new(handler),
        }
    }

    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        if let Self::Item { icon, .. } = &mut self {
            *icon = Some(name.into());
        }
        self
    }

    pub fn destructive(mut self) -> Self {
        if let Self::Item { destructive, .. } = &mut self {
            *destructive = true;
        }
        self
    }

    pub fn checked(mut self, value: bool) -> Self {
        if let Self::Item { checked, .. } = &mut self {
            *checked = value;
        }
        self
    }

    pub fn disabled(mut self, value: bool) -> Self {
        if let Self::Item { disabled, .. } = &mut self {
            *disabled = value;
        }
        self
    }

    /// Styles the item as a select option (`SelectItem`).
    pub fn option(mut self) -> Self {
        if let Self::Item { option, .. } = &mut self {
            *option = true;
        }
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum MenuAlign {
    Start,
    #[default]
    End,
}

#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    entries: Vec<MenuEntry>,
    min_width: f32,
    align: MenuAlign,
    offset: f32,
    above: bool,
    on_dismiss: Handler,
}

impl Menu {
    pub fn new(
        id: impl Into<ElementId>,
        on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            entries: Vec::new(),
            min_width: 180.,
            align: MenuAlign::End,
            offset: 4.,
            above: false,
            on_dismiss: Rc::new(on_dismiss),
        }
    }

    pub fn entry(mut self, entry: MenuEntry) -> Self {
        self.entries.push(entry);
        self
    }

    pub fn entries(mut self, entries: impl IntoIterator<Item = MenuEntry>) -> Self {
        self.entries.extend(entries);
        self
    }

    pub fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }

    pub fn align(mut self, align: MenuAlign) -> Self {
        self.align = align;
        self
    }

    pub fn offset(mut self, offset: f32) -> Self {
        self.offset = offset;
        self
    }

    /// Opens above the trigger (`side="top"`), as the video settings menu does.
    pub fn above(mut self) -> Self {
        self.above = true;
        self
    }
}

impl RenderOnce for Menu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette().clone();
        let dismiss = self.on_dismiss.clone();
        let mut panel = div()
            .id(self.id)
            .occlude()
            .flex()
            .flex_col()
            .min_w(px(self.min_width))
            .p(px(2.))
            .rounded(px(RADIUS_MD))
            .border_1()
            .text_color(p.foreground)
            .shadow(vec![BoxShadow {
                color: p.floating_shadow,
                offset: point(px(0.), px(18.)),
                blur_radius: px(48.),
                spread_radius: px(-24.),
                inset: false,
            }])
            .bg(p.surface_raised)
            .border_color(p.border_strong)
            .on_mouse_down_out(move |_, window, cx| dismiss(window, cx));
        for entry in self.entries {
            panel = panel.child(match entry {
                MenuEntry::Separator => div().my(px(2.)).h(px(1.)).bg(p.border).into_any_element(),
                MenuEntry::Custom(element) => element,
                MenuEntry::Item {
                    id,
                    icon: icon_name,
                    label,
                    destructive,
                    checked,
                    disabled,
                    option,
                    handler,
                } => {
                    let dismiss = self.on_dismiss.clone();
                    let (fg, icon_fg, hover_bg, hover_fg) = if destructive {
                        (p.danger, p.danger, p.danger_soft, p.danger)
                    } else if option {
                        // Its icon and check inherit the text color.
                        (p.foreground, p.foreground, p.accent, p.accent_foreground)
                    } else {
                        (
                            p.foreground_muted,
                            p.foreground_dim,
                            p.foreground.opacity(0.06),
                            p.foreground,
                        )
                    };
                    div()
                        .id(ElementId::Name(id))
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .h(px(32.))
                        .pl_3()
                        .pr(px(if checked { 32. } else { 12. }))
                        .rounded(px(RADIUS_MD))
                        .fs_sm()
                        .text_color(fg)
                        .when(disabled, |this| this.opacity(0.5))
                        .when(!disabled, |this| {
                            this.hover(move |style| style.bg(hover_bg).text_color(hover_fg))
                                .on_click(move |_, window, cx| {
                                    dismiss(window, cx);
                                    handler(window, cx);
                                })
                        })
                        .when_some(icon_name, |this, name| {
                            let glyph = icon(&name).size(px(16.));
                            this.child(if option {
                                glyph
                            } else {
                                glyph.text_color(icon_fg)
                            })
                        })
                        .child(label)
                        .when(checked, |this| {
                            this.child(div().absolute().right(px(8.)).child(
                                icon("check").size(px(16.)).map(|check| {
                                    if option {
                                        check
                                    } else {
                                        check.text_color(p.accent)
                                    }
                                }),
                            ))
                        })
                        .into_any_element()
                }
            });
        }
        let corner = match (self.above, self.align) {
            (false, MenuAlign::Start) => Anchor::TopLeft,
            (false, MenuAlign::End) => Anchor::TopRight,
            (true, MenuAlign::Start) => Anchor::BottomLeft,
            (true, MenuAlign::End) => Anchor::BottomRight,
        };
        let offset = if self.above {
            -self.offset
        } else {
            self.offset
        };
        // Pinned to the trigger's bottom (or top) edge, aligned to one of its
        // sides.
        div()
            .absolute()
            .map(|this| {
                if self.above {
                    this.bottom_full()
                } else {
                    this.top_full()
                }
            })
            .map(|this| match self.align {
                MenuAlign::Start => this.left_0(),
                MenuAlign::End => this.right_0(),
            })
            .child(
                deferred(
                    anchored()
                        .anchor(corner)
                        .snap_to_window_with_margin(px(8.))
                        .offset(point(px(0.), px(offset)))
                        .child(panel),
                )
                .with_priority(1),
            )
    }
}

/// Whether a popup is open. A click outside closes it before the click
/// reaches anything, so a click on its own trigger would reopen it; `toggle`
/// ignores that click.
#[derive(Clone, Copy, Default)]
pub struct Popup {
    open: bool,
    closed_at: Option<std::time::Instant>,
}

impl Popup {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.open = false;
        } else if self
            .closed_at
            .is_none_or(|closed| closed.elapsed() > std::time::Duration::from_millis(250))
        {
            self.open = true;
        }
    }

    pub fn dismiss(&mut self) {
        if self.open {
            self.open = false;
            self.closed_at = Some(std::time::Instant::now());
        }
    }
}
