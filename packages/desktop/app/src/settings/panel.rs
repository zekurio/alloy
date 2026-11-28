//! The building blocks of a settings panel (`settings-panel.tsx`, plus
//! `@alloy/ui`'s `SettingRow`, `List`, and `LoadingState`): the stack of
//! subsections, each subsection's heading with its optional action, rows
//! with an optional footer, bordered lists, and the select popups a panel
//! keeps open state for. Subsections report where they sit, so the sidebar
//! can list them under the open section (`settings-sections-context.tsx`).

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::t;
use crate::theme::ActivePalette;
use crate::ui::controls::{Select, SelectOption, Tone, callout};
use crate::ui::menu::Popup;
use crate::ui::{Button, RADIUS_LG, RADIUS_MD, TextScale, spinner};

/// `SettingsSections`: subsections 40px apart, set off by whitespace and
/// heading weight alone.
pub fn sections() -> Div {
    div().flex().flex_col().gap(px(40.)).w_full()
}

/// `SettingsSubsection`: an 18px heading with an optional description and
/// action, above its content. The sidebar lists it under the open section
/// by its title, which must be unique within the panel.
pub fn subsection(
    title: impl Into<SharedString>,
    description: Option<AnyElement>,
    action: Option<AnyElement>,
    cx: &App,
) -> Div {
    let title = title.into();
    subsection_with(
        title.clone(),
        title.into_any_element(),
        description,
        action,
        cx,
    )
}

/// A [`subsection`] whose heading is more than its title, such as an icon
/// beside it. `label` names it in the sidebar.
pub fn subsection_with(
    label: SharedString,
    heading: AnyElement,
    description: Option<AnyElement>,
    action: Option<AnyElement>,
    cx: &App,
) -> Div {
    let p = cx.palette();
    let copy = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .min_w_0()
        .child(
            div()
                .fs_lg()
                .semibold()
                .text_color(p.foreground)
                .child(heading),
        )
        .when_some(description, |this, description| {
            this.child(
                div()
                    .fs_sm()
                    .text_color(p.foreground_dim)
                    .child(description),
            )
        });
    div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(
            canvas(
                move |bounds, _, cx| Subsections::record(label.clone(), bounds.top(), cx),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_0(),
        )
        .child(intro(copy, action, cx))
}

/// `SettingsIntro`: copy with the button that acts on it, side by side.
pub fn intro(copy: impl IntoElement, action: Option<AnyElement>, cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(24.))
        .text_color(cx.palette().foreground_muted)
        .child(div().flex_1().min_w_0().child(copy))
        .when_some(action, |this, action| {
            this.child(div().flex_none().child(action))
        })
}

/// A subsection description as plain text.
pub fn text(value: impl Into<SharedString>) -> Option<AnyElement> {
    Some(value.into().into_any_element())
}

/// `LoadingState variant="panel"`: a 16px spinner centered in 128px.
pub fn loading(cx: &App) -> Div {
    div()
        .flex()
        .h(px(128.))
        .items_center()
        .justify_center()
        .child(spinner(16., cx.palette().foreground_muted))
}

/// `SettingRow`: title and description on the left, a control on the right,
/// and an optional full-width footer underneath. Stack rows with
/// [`crate::ui::controls::setting_rows`].
#[derive(IntoElement)]
pub struct SettingRow {
    title: SharedString,
    description: Option<AnyElement>,
    control: Option<AnyElement>,
    footer: Vec<AnyElement>,
    align_start: bool,
    label: bool,
}

pub type Row = SettingRow;

pub fn setting_row(title: impl Into<SharedString>) -> SettingRow {
    SettingRow::new(title)
}

impl SettingRow {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            description: None,
            control: None,
            footer: Vec::new(),
            align_start: false,
            label: false,
        }
    }

    pub fn description(mut self, description: impl IntoElement) -> Self {
        self.description = Some(description.into_any_element());
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer.push(footer.into_any_element());
        self
    }

    /// `align="start"`: the control lines up with the title.
    pub fn align_start(mut self) -> Self {
        self.align_start = true;
        self
    }

    /// A title bound to its control (`htmlFor`). The web renders it as an
    /// inline `<label>`, whose line takes the page's 21px line height.
    pub fn label(mut self) -> Self {
        self.label = true;
        self
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette().clone();
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap(px(16.))
                    .map(|this| {
                        if self.align_start {
                            this.items_start()
                        } else {
                            this.items_center()
                        }
                    })
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .fs_sm()
                                    .when(self.label, |this| this.line_height(px(21.)))
                                    .medium()
                                    .text_color(p.foreground)
                                    .child(self.title),
                            )
                            .when_some(self.description, |this, description| {
                                this.child(
                                    div()
                                        .mt(px(4.))
                                        .fs_xs()
                                        .text_color(p.foreground_dim)
                                        .child(description),
                                )
                            }),
                    )
                    .when_some(self.control, |this, control| {
                        this.child(div().flex_none().child(control))
                    }),
            )
            .children(self.footer)
    }
}

/// Rows separated by hairlines with `pad` above and below each line, for
/// rows that keep the `SettingRows` rhythm at their own spacing.
pub fn divided(rows: impl IntoIterator<Item = AnyElement>, pad: f32, cx: &App) -> Div {
    let border = cx.palette().border;
    let rows: Vec<AnyElement> = rows.into_iter().collect();
    let count = rows.len();
    div()
        .flex()
        .flex_col()
        .children(rows.into_iter().enumerate().map(move |(index, row)| {
            div()
                .when(index + 1 < count, |this| {
                    this.border_b_1().border_color(border).pb(px(pad))
                })
                .when(index > 0, |this| this.pt(px(pad)))
                .child(row)
        }))
}

/// `List`: a bordered block of rows separated by hairlines.
pub fn list(rows: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    let p = cx.palette();
    let border = p.border;
    div()
        .flex()
        .flex_none()
        .flex_col()
        .overflow_hidden()
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(border)
        .bg(p.surface_raised.opacity(0.4))
        .children(rows.into_iter().enumerate().map(move |(index, row)| {
            div()
                .when(index > 0, |this| this.border_t_1().border_color(border))
                .child(row)
        }))
}

/// `ListItem`: a 56px-high row; put a `flex_1().min_w_0()` block first and
/// `flex_none()` controls after it.
pub fn list_item() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .min_h(px(56.))
        .px(px(14.))
        .py(px(10.))
}

/// `Card`: a bordered panel on the raised surface.
pub fn card(cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .overflow_hidden()
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(p.border)
        .bg(p.surface_raised.opacity(0.4))
        .text_color(p.foreground)
}

/// `ListItemButton`: a [`list`] row that opens what it names. `actions`
/// change the item in place and sit before the chevron.
pub fn list_item_button(
    id: impl Into<ElementId>,
    content: impl IntoElement,
    actions: Option<AnyElement>,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let p = cx.palette();
    let hover = p.surface_raised.opacity(0.6);
    let on_click = Rc::new(on_click);
    let chevron_click = on_click.clone();
    let chevron = crate::ui::icon_sized("chevron-right", 16., p.foreground_faint);
    let has_actions = actions.is_some();
    div()
        .id(id)
        .flex()
        .items_stretch()
        .hover(move |style| style.bg(hover))
        .child(
            list_item()
                .id("target")
                .flex_1()
                .min_w_0()
                .cursor_pointer()
                .on_click(move |_, window, cx| on_click(window, cx))
                .child(content)
                .when(!has_actions, |this| {
                    this.child(div().flex_none().child(chevron.clone()))
                }),
        )
        .when_some(actions, |this, actions| {
            this.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .child(actions),
            )
            .child(
                div()
                    .id("chevron")
                    .flex()
                    .flex_none()
                    .items_center()
                    .pr(px(14.))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| chevron_click(window, cx))
                    .child(chevron),
            )
        })
}

/// Reports the width its parent lays out, for grids that size their columns
/// like CSS `auto-fill`. Place it in a `relative` parent; `set` returns
/// whether the width changed.
pub fn measure<V: 'static>(view: WeakEntity<V>, set: fn(&mut V, f32) -> bool) -> impl IntoElement {
    canvas(
        move |bounds, _, cx| {
            let width = f32::from(bounds.size.width);
            view.update(cx, |view, cx| {
                if set(view, width) {
                    cx.notify();
                }
            })
            .ok();
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// `ListEmpty`: a centered muted line for an empty collection.
pub fn list_empty(title: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .py_6()
        .text_center()
        .fs_sm()
        .text_color(cx.palette().foreground_muted)
        .child(title.into())
}

/// Open state for each select in a panel, by id.
#[derive(Default)]
pub struct Popups(HashMap<SharedString, Popup>);

impl Popups {
    pub fn is_open(&self, id: &str) -> bool {
        self.0.get(id).is_some_and(Popup::is_open)
    }

    pub fn toggle(&mut self, id: &str) {
        self.0.entry(id.to_owned().into()).or_default().toggle();
    }

    pub fn dismiss(&mut self, id: &str) {
        if let Some(popup) = self.0.get_mut(id) {
            popup.dismiss();
        }
    }
}

/// A view that keeps [`Popups`] for its selects.
pub trait HasPopups: 'static {
    fn popups(&mut self) -> &mut Popups;
}

/// A [`Select`] whose open state lives in the view's [`Popups`] under `id`.
/// The caller adds the options and `on_select`.
pub fn select<V: HasPopups, K: Clone + PartialEq + 'static>(
    id: impl Into<SharedString>,
    value: Option<K>,
    popups: &Popups,
    cx: &Context<V>,
) -> Select<K> {
    let id: SharedString = id.into();
    let open = popups.is_open(&id);
    let toggle = cx.weak_entity();
    let dismiss = toggle.clone();
    let (toggle_id, dismiss_id) = (id.clone(), id.clone());
    Select::new(id, value, open)
        .on_toggle(move |_, cx| {
            toggle
                .update(cx, |view, cx| {
                    view.popups().toggle(&toggle_id);
                    cx.notify();
                })
                .ok();
        })
        .on_dismiss(move |_, cx| {
            dismiss
                .update(cx, |view, cx| {
                    view.popups().dismiss(&dismiss_id);
                    cx.notify();
                })
                .ok();
        })
}

/// Options for a [`select`] over a fixed list, labelled by `label`.
pub fn options<K: Clone>(values: &[K], label: impl Fn(&K) -> SharedString) -> Vec<SelectOption<K>> {
    values
        .iter()
        .map(|value| SelectOption::new(value.clone(), label(value)))
        .collect()
}

/// `useActionFeedback`: how the last run of a button's action went.
#[derive(Clone, Default, PartialEq)]
pub enum Feedback {
    #[default]
    Idle,
    Pending,
    Success,
    Error(String),
}

impl Feedback {
    pub fn pending(&self) -> bool {
        *self == Feedback::Pending
    }

    /// Runs `task`, keeping the view's feedback at `field` current. Success
    /// shows for 1.4 seconds before the button returns to idle. The caller
    /// reports a failure (a toast); the button only shows that one happened.
    /// Every update of the view happens in the spawned task, so this is safe
    /// to call while that view is itself being updated.
    pub fn run<V: 'static>(
        view: WeakEntity<V>,
        field: impl Fn(&mut V) -> &mut Feedback + 'static,
        task: Task<Result<(), String>>,
        cx: &mut App,
    ) -> Task<Result<(), String>> {
        let field = Rc::new(field);
        let setter = field.clone();
        let set = move |view: &WeakEntity<V>, value: Feedback, cx: &mut AsyncApp| {
            view.update(cx, |view, cx| {
                *setter(view) = value;
                cx.notify();
            })
            .ok();
        };
        cx.spawn(async move |cx| {
            set(&view, Feedback::Pending, cx);
            let result = task.await;
            match &result {
                Ok(()) => {
                    set(&view, Feedback::Success, cx);
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(1400))
                        .await;
                    view.update(cx, |view, cx| {
                        if *field(view) == Feedback::Success {
                            *field(view) = Feedback::Idle;
                            cx.notify();
                        }
                    })
                    .ok();
                }
                Err(message) => set(&view, Feedback::Error(message.clone()), cx),
            }
            result
        })
    }
}

/// `FeedbackButton`: the idle label, a spinner with `pending` while the
/// action runs, then a check with `success` or an alert with `error`.
pub fn feedback_button(
    id: impl Into<ElementId>,
    feedback: &Feedback,
    icon: &'static str,
    label: SharedString,
    pending: SharedString,
    success: SharedString,
    error: SharedString,
) -> Button {
    let button = Button::new(id);
    match feedback {
        Feedback::Idle => button.icon(icon).label(label),
        Feedback::Pending => button.loading(true).label(pending),
        Feedback::Success => button.icon("check").label(success),
        Feedback::Error(_) => button.icon("circle-alert").label(error),
    }
}

/// A 32px rounded tile on the raised surface holding a row's glyph.
pub fn icon_tile(size: f32, glyph: impl IntoElement, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(RADIUS_MD))
        .bg(p.surface_raised)
        .text_color(p.foreground_muted)
        .child(glyph)
}

/// A switch as a setting row's control. The web's switch is inline, so it
/// sits on the text baseline of a 21px line and rides a few pixels above the
/// row's center; the space under it reproduces that.
pub fn inline_switch(switch: crate::ui::controls::Switch) -> Div {
    div().pb(px(4.)).child(switch)
}

/// `LoadErrorCallout`: a settings panel's data failed to load.
pub fn load_error(
    message: SharedString,
    on_retry: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    callout(
        Tone::Danger,
        Some("circle-alert"),
        div()
            .flex()
            .flex_1()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(message)
            .child(
                Button::new("load-error-retry")
                    .outline()
                    .small()
                    .icon("refresh-ccw")
                    .label(t("Try again"))
                    .on_click(on_retry),
            ),
        cx,
    )
}

/// `errorMessage`: the server's message, translated, else `fallback`.
pub fn error_message(error: &anyhow::Error, fallback: &str) -> SharedString {
    let message = error.to_string();
    let message = message.trim();
    t(if message.is_empty() {
        fallback
    } else {
        message
    })
}

/// One subsection's heading as the sidebar lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct SubsectionEntry {
    /// The subsection's title, which is also its key within the panel.
    pub label: SharedString,
    /// The heading's top edge in window coordinates.
    pub top: Pixels,
}

/// The subsections the open panel painted in the last frame, in order.
/// Subsections record themselves while they lay out; the dialog takes the
/// list once per frame.
#[derive(Default)]
pub struct Subsections {
    painting: Vec<SubsectionEntry>,
    pub painted: Vec<SubsectionEntry>,
}

impl Global for Subsections {}

impl Subsections {
    fn record(label: SharedString, top: Pixels, cx: &mut App) {
        let store = cx.default_global::<Subsections>();
        store.painting.retain(|entry| entry.label != label);
        store.painting.push(SubsectionEntry { label, top });
    }

    /// Ends a frame: what was recorded becomes [`Self::painted`]. Returns
    /// whether it changed, so the sidebar can catch up.
    pub fn finish_frame(cx: &mut App) -> bool {
        let store = cx.default_global::<Subsections>();
        let mut painted = std::mem::take(&mut store.painting);
        painted.sort_by(|a, b| {
            a.top
                .partial_cmp(&b.top)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let changed = painted != store.painted;
        store.painted = painted;
        changed
    }

    pub fn clear(cx: &mut App) {
        cx.set_global(Subsections::default());
    }
}
