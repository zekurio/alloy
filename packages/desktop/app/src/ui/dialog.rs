//! Modals (`@alloy/ui`'s Dialog and AlertDialog). Each open modal is a view
//! on a stack drawn above the whole window, over a dimmed backdrop. Escape or
//! a click on the backdrop asks the top modal to close.
//!
//! A modal view renders its own panel, usually with [`panel`] and the
//! header/body/footer helpers, and closes itself with [`close`].

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Button, TextScale};
use crate::i18n::t;
use crate::theme::ActivePalette;

/// A view that can sit on the modal stack.
pub trait ModalView: Render {
    /// Escape or a backdrop click; return false to stay open (an unsaved
    /// form, a running upload).
    fn request_dismiss(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        true
    }

    /// Whether the backdrop dims the window. Full-window modals that paint
    /// their own background turn it off.
    fn backdrop(&self) -> bool {
        true
    }
}

type DismissRequest = Rc<dyn Fn(&mut Window, &mut App) -> bool>;

struct Entry {
    id: EntityId,
    view: AnyView,
    focus: FocusHandle,
    restore_focus: Option<FocusHandle>,
    request_dismiss: DismissRequest,
    backdrop: Rc<dyn Fn(&App) -> bool>,
}

#[derive(Default)]
struct Modals {
    stack: Vec<Entry>,
}

impl Global for Modals {}

/// Pushes `view` on the stack and focuses it.
pub fn open<V: ModalView>(view: Entity<V>, window: &mut Window, cx: &mut App) {
    let id = view.entity_id();
    let focus = cx.focus_handle();
    let restore_focus = window.focused(cx);
    let dismiss_view = view.downgrade();
    let request_dismiss: DismissRequest = Rc::new(move |window, cx| {
        dismiss_view
            .update(cx, |view, cx| view.request_dismiss(window, cx))
            .unwrap_or(true)
    });
    let backdrop_view = view.downgrade();
    let backdrop = Rc::new(move |cx: &App| {
        backdrop_view
            .upgrade()
            .is_none_or(|view| view.read(cx).backdrop())
    });
    focus.focus(window, cx);
    let modals = cx.default_global::<Modals>();
    modals.stack.retain(|entry| entry.id != id);
    modals.stack.push(Entry {
        id,
        view: view.into(),
        focus,
        restore_focus,
        request_dismiss,
        backdrop,
    });
    window.refresh();
}

/// Removes the modal showing `view`, returning focus to where it was.
pub fn close(view: EntityId, window: &mut Window, cx: &mut App) {
    let Some(modals) = cx.try_global::<Modals>() else {
        return;
    };
    let Some(index) = modals.stack.iter().position(|entry| entry.id == view) else {
        return;
    };
    let entry = cx.global_mut::<Modals>().stack.remove(index);
    if let Some(focus) = entry.restore_focus {
        focus.focus(window, cx);
    } else if let Some(top) = cx
        .global::<Modals>()
        .stack
        .last()
        .map(|top| top.focus.clone())
    {
        top.focus(window, cx);
    }
    window.refresh();
}

/// Closes every modal, for sign-out and server switches.
pub fn close_all(window: &mut Window, cx: &mut App) {
    if cx.has_global::<Modals>() {
        cx.global_mut::<Modals>().stack.clear();
    }
    window.refresh();
}

pub fn is_open<V: 'static>(cx: &App) -> bool {
    cx.try_global::<Modals>().is_some_and(|modals| {
        modals
            .stack
            .iter()
            .any(|entry| entry.view.entity_type() == std::any::TypeId::of::<V>())
    })
}

pub fn any_open(cx: &App) -> bool {
    cx.try_global::<Modals>()
        .is_some_and(|modals| !modals.stack.is_empty())
}

fn dismiss_top(id: EntityId, window: &mut Window, cx: &mut App) {
    let request = cx
        .try_global::<Modals>()
        .and_then(|modals| modals.stack.iter().find(|entry| entry.id == id))
        .map(|entry| entry.request_dismiss.clone());
    if let Some(request) = request
        && request(window, cx)
    {
        close(id, window, cx);
    }
}

/// Every open modal, bottom to top. The root view draws this last.
pub fn layer(cx: &App) -> impl IntoElement {
    let p = cx.palette().clone();
    let entries: Vec<_> = cx
        .try_global::<Modals>()
        .map(|modals| {
            modals
                .stack
                .iter()
                .map(|entry| {
                    (
                        entry.id,
                        entry.view.clone(),
                        entry.focus.clone(),
                        (entry.backdrop)(cx),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    div()
        .absolute()
        .inset_0()
        .when(entries.is_empty(), |this| this.invisible())
        .children(entries.into_iter().map(move |(id, view, focus, backdrop)| {
            div()
                .id(ElementId::Name(format!("modal-{id}").into()))
                .key_context("Modal")
                .track_focus(&focus)
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .when(backdrop, |this| this.bg(p.overlay))
                .on_key_down(move |event, window, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        dismiss_top(id, window, cx);
                    }
                })
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    dismiss_top(id, window, cx)
                })
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(view)
        }))
}

/// The dialog box (`DialogContent`): a bordered surface that swallows clicks
/// so they don't reach the backdrop. `width` is its max width.
pub fn panel(width: f32, cx: &App) -> Div {
    let p = cx.palette().clone();
    div()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .relative()
        .flex()
        .flex_col()
        .w(px(width))
        .max_w(relative(1.))
        .max_h(relative(1.))
        .overflow_hidden()
        .rounded(px(super::RADIUS_LG))
        .border_1()
        .border_color(p.border)
        .bg(p.surface)
        .text_color(p.foreground)
        .shadow(floating_shadow(cx))
}

/// The roomier `variant="secondary"` box: softer border. Its `rounded-xl`
/// is `radius-lg`, as Alloy caps radii there.
pub fn panel_secondary(width: f32, cx: &App) -> Div {
    let p = cx.palette().clone();
    panel(width, cx).border_color(p.border.opacity(0.8))
}

/// `shadow-lg` in the floating shadow color.
pub fn floating_shadow(cx: &App) -> Vec<BoxShadow> {
    let shadow = cx.palette().floating_shadow;
    vec![
        BoxShadow {
            color: shadow.opacity(0.1),
            offset: point(px(0.), px(10.)),
            blur_radius: px(15.),
            spread_radius: px(-3.),
            inset: false,
        },
        BoxShadow {
            color: shadow.opacity(0.1),
            offset: point(px(0.), px(4.)),
            blur_radius: px(6.),
            spread_radius: px(-4.),
            inset: false,
        },
    ]
}

/// Title and optional description (`DialogHeader`).
pub fn header(title: impl Into<SharedString>, description: Option<SharedString>, cx: &App) -> Div {
    let p = cx.palette().clone();
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(24.))
        .pt(px(20.))
        .child(
            div()
                .fs_lg()
                .line_height(px(22.))
                .semibold()
                .text_color(p.foreground)
                .child(title.into()),
        )
        .when_some(description, |this, description| {
            this.child(
                div()
                    .fs_sm()
                    .text_color(p.foreground_dim)
                    .child(description),
            )
        })
}

/// A header with a close button on the right, for dialogs without a footer.
pub fn header_with_close(
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    div()
        .relative()
        .child(header(title, description, cx).pr(px(48.)))
        .child(
            div().absolute().top(px(16.)).right(px(16.)).child(
                Button::new("dialog-close")
                    .ghost()
                    .size(super::ButtonSize::IconSm)
                    .icon("x")
                    .tooltip(t("Close"))
                    .on_click(move |_, window, cx| on_close(window, cx)),
            ),
        )
}

pub fn body() -> Div {
    div().px(px(24.)).py(px(16.))
}

/// Right-aligned actions (`DialogFooter`). Outline and secondary buttons in
/// it should use [`Button::quiet`] so the primary action stands alone.
pub fn footer() -> Div {
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(8.))
        .px(px(24.))
        .pb(px(20.))
}

/// A confirm dialog (`ConfirmActionDialog`): title, description, Cancel, and
/// a confirm button that runs `on_confirm`, which returns a future so the
/// button can show progress. The dialog closes when it resolves to Ok; an Err
/// shows as a toast and leaves the dialog open to try again.
type ConfirmAction = Rc<dyn Fn(&mut Window, &mut App) -> Task<Result<(), String>>>;

pub struct ConfirmDialog {
    title: SharedString,
    description: SharedString,
    confirm_label: SharedString,
    pending_label: Option<SharedString>,
    destructive: bool,
    pending: bool,
    on_confirm: ConfirmAction,
}

impl ConfirmDialog {
    pub fn open(
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        confirm_label: impl Into<SharedString>,
        destructive: bool,
        on_confirm: impl Fn(&mut Window, &mut App) -> Task<Result<(), String>> + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        Self::open_with_pending(
            title,
            description,
            confirm_label,
            None,
            destructive,
            on_confirm,
            window,
            cx,
        );
    }

    /// [`Self::open`] with the label the confirm button shows while it runs
    /// (`pendingLabel`).
    #[allow(clippy::too_many_arguments)]
    pub fn open_with_pending(
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        confirm_label: impl Into<SharedString>,
        pending_label: Option<SharedString>,
        destructive: bool,
        on_confirm: impl Fn(&mut Window, &mut App) -> Task<Result<(), String>> + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|_| Self {
            title: title.into(),
            description: description.into(),
            confirm_label: confirm_label.into(),
            pending_label,
            destructive,
            pending: false,
            on_confirm: Rc::new(on_confirm),
        });
        open(view, window, cx);
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        self.pending = true;
        let task = (self.on_confirm)(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => close(cx.entity_id(), window, cx),
                Err(error) => {
                    this.pending = false;
                    super::toast::error(error, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

impl ModalView for ConfirmDialog {
    fn request_dismiss(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.pending
    }
}

impl Render for ConfirmDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let id = cx.entity_id();
        let pending = self.pending;
        // AlertDialogContent: max-w-sm, rounded-xl, p-4, gap-4, popover bg.
        panel(384., cx)
            .border_color(p.border.opacity(0.8))
            .p(px(16.))
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().fs_base().medium().child(self.title.clone()))
                    .child(
                        div()
                            .fs_sm()
                            .text_color(p.foreground_dim)
                            .child(self.description.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("confirm-cancel")
                            .outline()
                            .label(t("Cancel"))
                            .disabled(pending)
                            .on_click(move |_, window, cx| close(id, window, cx)),
                    )
                    .child(
                        Button::new("confirm-action")
                            .variant(if self.destructive {
                                super::ButtonVariant::Destructive
                            } else {
                                super::ButtonVariant::Primary
                            })
                            .label(match &self.pending_label {
                                Some(label) if pending => label.clone(),
                                _ => self.confirm_label.clone(),
                            })
                            .loading(pending)
                            .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))),
                    ),
            )
    }
}
