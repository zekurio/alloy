//! `@alloy/ui`'s `PopoverContent`: a floating panel pinned under its
//! trigger. The owner keeps whether it's open (see [`crate::ui::menu::Popup`])
//! and closes it from `on_dismiss`, which fires on a click outside.

use gpui_kit::*;

use crate::theme::ActivePalette;
use crate::ui::RADIUS_LG;
use crate::ui::dialog::floating_shadow;

/// The panel (`w-72 p-2.5 gap-2.5`, ring and shadow), `width` wide.
pub fn panel(width: f32, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .occlude()
        .flex()
        .flex_col()
        .gap(px(10.))
        .w(px(width))
        .p(px(10.))
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(p.foreground.opacity(0.1))
        .bg(p.surface_raised)
        .text_color(p.foreground)
        .shadow(floating_shadow(cx))
}

/// Pins `panel` 4px under the trigger's bottom-left corner, or 4px above its
/// top-left corner when there is more room there (the positioner's collision
/// flip). Place it in the trigger's `relative` parent.
pub fn below(
    id: impl Into<ElementId>,
    panel: Div,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    pin(id, panel, false, on_dismiss)
}

/// Like [`below`], lined up with the trigger's right edge (`align="end"`).
pub fn below_end(
    id: impl Into<ElementId>,
    panel: Div,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    pin(id, panel, true, on_dismiss)
}

fn pin(
    id: impl Into<ElementId>,
    panel: Div,
    end: bool,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    let (corner, anchor) = if end {
        (Anchor::BottomRight, Anchor::TopRight)
    } else {
        (Anchor::BottomLeft, Anchor::TopLeft)
    };
    let panel = panel
        .id(id)
        .on_mouse_down_out(move |_, window, cx| on_dismiss(window, cx));
    // This layer covers the trigger's parent, so its bounds are the
    // trigger's. Attaching to them lets the panel move above the trigger
    // when it doesn't fit below. The bounds are known only once laid out, so
    // the panel is laid out and deferred here, as `deferred` would.
    div().absolute().inset_0().child(
        canvas(
            move |trigger, window, cx| {
                let mut popup = anchored()
                    .attach(trigger, corner)
                    .anchor(anchor)
                    .offset(point(px(0.), px(4.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(panel)
                    .into_any_element();
                popup.layout_as_root(AvailableSpace::min_size(), window, cx);
                window.defer_draw(popup, trigger.origin, 1, None);
            },
            |_, _, _, _| {},
        )
        .size_full(),
    )
}
