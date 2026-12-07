//! The clip metadata form's inline pickers (`PeoplePicker`, `HashtagPicker`
//! in `clip-metadata-pickers.tsx`): chips for what is picked, then a chip
//! that turns into a search input with a ghost completion and a suggestion
//! list.

use std::time::Duration;

use futures::future::BoxFuture;
use gpui_kit::component::input::{
    Backspace, Enter, Escape, IndentInline, InputEvent, InputState, MoveDown, MoveRight, MoveUp,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{bare_input, sanitize_tag};
use crate::api::{Api, UserSummary};
use crate::app::AppState;
use crate::i18n::t;
use crate::runtime;
use crate::theme::ActivePalette;
use crate::ui::smooth_scroll::{SmoothScroll, SmoothScrollExt as _};
use crate::ui::{RADIUS_LG, RADIUS_MD, RADIUS_SM, TextScale, avatar, icon_sized};
use gpui_kit::component::Size;

const DEBOUNCE: Duration = Duration::from_millis(200);
const PEOPLE_LIMIT: u32 = 8;
/// `w-56`.
pub const PICKER_WIDTH: f32 = 224.;

/// What a picker picks: people or hashtags.
pub trait PickerItem: Clone + PartialEq + Send + 'static {
    /// Typed text is a value of its own (hashtags): space, comma, and Enter
    /// commit it, Backspace on an empty draft removes the last one, and
    /// suggestions stay up while the next search loads.
    const FREE_FORM: bool;
    const ICON: &'static str;
    fn trigger_label() -> SharedString;
    fn placeholder() -> SharedString;
    fn key(&self) -> &str;
    /// What the completion ghost spells out.
    fn label(&self) -> &str;
    /// The value typed text stands for (free-form pickers only).
    fn from_draft(draft: &str) -> Option<Self>;
    /// Normalizes typed text as it changes.
    fn sanitize(draft: &str) -> String;
    fn search(api: Api, query: String) -> BoxFuture<'static, anyhow::Result<Vec<Self>>>;
    /// Hidden from suggestions besides what is already picked.
    fn excluded(&self, _cx: &App) -> bool {
        false
    }
    /// The picked chip, without its remove button.
    fn chip(&self, cx: &mut App) -> Div;
    fn option(&self, cx: &mut App) -> Div;
}

impl PickerItem for UserSummary {
    const FREE_FORM: bool = false;
    const ICON: &'static str = "at-sign";

    fn trigger_label() -> SharedString {
        t("Tag people")
    }

    fn placeholder() -> SharedString {
        t("Search people...")
    }

    fn key(&self) -> &str {
        &self.id
    }

    fn label(&self) -> &str {
        &self.username
    }

    fn from_draft(_: &str) -> Option<Self> {
        None
    }

    fn sanitize(draft: &str) -> String {
        draft.to_owned()
    }

    fn search(api: Api, query: String) -> BoxFuture<'static, anyhow::Result<Vec<Self>>> {
        Box::pin(async move { api.search_users(query.trim(), PEOPLE_LIMIT).await })
    }

    /// You don't tag yourself.
    fn excluded(&self, cx: &App) -> bool {
        AppState::user(cx).is_some_and(|user| user.id == self.id)
    }

    /// `PersonChip`.
    fn chip(&self, cx: &mut App) -> Div {
        let p = cx.palette().clone();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(32.))
            .py(px(2.))
            .pl_1()
            .pr(px(6.))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(p.border)
            .bg(p.surface_raised)
            .fs_sm()
            .text_color(p.foreground)
            .child(user_avatar(self, cx))
            .child(
                div()
                    .max_w(px(160.))
                    .min_w_0()
                    .truncate()
                    .medium()
                    .child(self.username.clone()),
            )
    }

    fn option(&self, cx: &mut App) -> Div {
        div().child(user_avatar(self, cx)).child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(self.username.clone()),
        )
    }
}

fn user_avatar(user: &UserSummary, cx: &mut App) -> Div {
    let image = user
        .image
        .as_deref()
        .and_then(|image| AppState::api(cx).map(|api| api.resolve(image)));
    avatar(&user.id, image.as_deref(), 24., cx)
}

impl PickerItem for String {
    const FREE_FORM: bool = true;
    const ICON: &'static str = "hash";

    fn trigger_label() -> SharedString {
        t("Add hashtag")
    }

    fn placeholder() -> SharedString {
        t("Add hashtag...")
    }

    fn key(&self) -> &str {
        self
    }

    fn label(&self) -> &str {
        self
    }

    fn from_draft(draft: &str) -> Option<Self> {
        Some(sanitize_tag(draft)).filter(|tag| !tag.is_empty())
    }

    fn sanitize(draft: &str) -> String {
        sanitize_tag(draft)
    }

    fn search(api: Api, query: String) -> BoxFuture<'static, anyhow::Result<Vec<Self>>> {
        Box::pin(async move { api.search_tags(&query).await })
    }

    fn chip(&self, cx: &mut App) -> Div {
        let p = cx.palette().clone();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_1()
            .h(px(32.))
            .px(px(10.))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(p.border)
            .bg(p.surface_raised)
            .fs_sm()
            .text_color(p.foreground)
            .child(format!("#{self}"))
    }

    fn option(&self, cx: &mut App) -> Div {
        let faint = cx.palette().foreground_faint;
        div()
            .child(icon_sized("hash", 14., faint))
            .child(div().flex_1().min_w_0().truncate().child(self.clone()))
    }
}

pub enum PickerEvent {
    Changed,
}

/// Suggestions and the query they answer.
struct Suggestions<T> {
    query: String,
    rows: Vec<T>,
}

/// Picked values and the inline search that adds more
/// (`useInlinePicker`, `PickerInputShell`, `PickerListbox`).
pub struct Picker<T: PickerItem> {
    value: Vec<T>,
    disabled: bool,
    /// The search input while the picker is open.
    input: Option<(Entity<InputState>, Subscription)>,
    /// The draft once it settled for the debounce.
    settled: String,
    suggestions: Option<Suggestions<T>>,
    active: usize,
    /// Whether the arrow keys moved the highlight since the list changed.
    navigated: bool,
    generation: u64,
    list_bounds: Option<Bounds<Pixels>>,
}

impl<T: PickerItem> EventEmitter<PickerEvent> for Picker<T> {}

impl<T: PickerItem> Picker<T> {
    pub fn new(value: Vec<T>) -> Self {
        Self {
            value,
            disabled: false,
            input: None,
            settled: String::new(),
            suggestions: None,
            active: 0,
            navigated: false,
            generation: 0,
            list_bounds: None,
        }
    }

    pub fn value(&self) -> &[T] {
        &self.value
    }

    pub fn set_value(&mut self, value: Vec<T>, cx: &mut Context<Self>) {
        self.value = value;
        cx.notify();
    }

    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.disabled = disabled;
        if disabled {
            self.close(cx);
        }
        cx.notify();
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(T::placeholder()));
        let subscription = cx.subscribe_in(&input, window, |this, input, event, window, cx| {
            if let InputEvent::Change = event {
                this.on_change(input.clone(), window, cx);
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.input = Some((input, subscription));
        self.settled.clear();
        self.suggestions = None;
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.input = None;
        self.generation += 1;
        cx.notify();
    }

    fn draft(&self, cx: &App) -> String {
        self.input
            .as_ref()
            .map(|(input, _)| input.read(cx).value().to_string())
            .unwrap_or_default()
    }

    fn set_draft(&mut self, draft: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((input, _)) = &self.input {
            input.update(cx, |input, cx| {
                input.set_value(draft.to_owned(), window, cx)
            });
        }
        self.schedule(draft.to_owned(), cx);
    }

    fn on_change(
        &mut self,
        input: Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let raw = input.read(cx).value().to_string();
        if T::FREE_FORM && raw.contains([' ', ',']) {
            // Space and comma end a hashtag.
            let typed = raw.split([' ', ',']).next().unwrap_or_default().to_owned();
            self.commit_draft(&typed, window, cx);
            return;
        }
        let draft = T::sanitize(&raw);
        if draft != raw {
            input.update(cx, |input, cx| input.set_value(draft.clone(), window, cx));
        }
        self.schedule(draft, cx);
    }

    /// Searches `draft` once typing pauses.
    fn schedule(&mut self, draft: String, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        let Some(api) = AppState::api(cx) else { return };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let current = this
                .update(cx, |this, cx| {
                    let current = this.generation == generation;
                    if current {
                        this.settled = draft.clone();
                        cx.notify();
                    }
                    current
                })
                .unwrap_or(false);
            if !current || draft.trim().is_empty() {
                return;
            }
            let query = draft.clone();
            let result = runtime::io(T::search(api, query)).await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(rows) => {
                        this.suggestions = Some(Suggestions { query: draft, rows });
                        this.active = 0;
                        this.navigated = false;
                    }
                    Err(error) => log::warn!("Picker search failed: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The suggestions to show, when the list is open.
    fn candidates(&self, cx: &App) -> Vec<T> {
        let draft = self.draft(cx);
        if self.input.is_none() || self.settled != draft || draft.trim().is_empty() {
            return Vec::new();
        }
        let Some(suggestions) = &self.suggestions else {
            return Vec::new();
        };
        if !T::FREE_FORM && suggestions.query != self.settled {
            return Vec::new();
        }
        suggestions
            .rows
            .iter()
            .filter(|row| !self.value.iter().any(|picked| picked.key() == row.key()))
            .filter(|row| !row.excluded(cx))
            .cloned()
            .collect()
    }

    fn suggestion(&self, cx: &App) -> Option<T> {
        let candidates = self.candidates(cx);
        candidates
            .get(self.active.min(candidates.len().saturating_sub(1)))
            .cloned()
    }

    fn pick(&mut self, item: T, window: &mut Window, cx: &mut Context<Self>) {
        if !self.value.contains(&item) {
            self.value.push(item);
            cx.emit(PickerEvent::Changed);
        }
        self.set_draft("", window, cx);
        if let Some((input, _)) = &self.input {
            input.update(cx, |input, cx| input.focus(window, cx));
        }
    }

    fn commit_draft(&mut self, draft: &str, window: &mut Window, cx: &mut Context<Self>) {
        match T::from_draft(draft) {
            Some(item) => self.pick(item, window, cx),
            None => self.set_draft("", window, cx),
        }
    }

    fn remove(&mut self, key: &str, cx: &mut Context<Self>) {
        self.value.retain(|item| item.key() != key);
        cx.emit(PickerEvent::Changed);
        cx.notify();
    }

    fn move_active(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        let len = self.candidates(cx).len() as isize;
        if len == 0 {
            return false;
        }
        self.active = ((self.active as isize + step + len) % len) as usize;
        self.navigated = true;
        cx.notify();
        true
    }

    /// Tab and → take the suggestion the ghost text shows.
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match self.suggestion(cx) {
            Some(item) => {
                self.pick(item, window, cx);
                true
            }
            None => false,
        }
    }

    fn render_input(&self, input: &Entity<InputState>, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = cx.palette().clone();
        let draft = input.read(cx).value().to_string();
        let ghost = self
            .suggestion(cx)
            .map(|item| completion_tail(&draft, item.label()))
            .filter(|tail| !tail.is_empty());
        div()
            .id("picker-input")
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .h(px(32.))
            .px(px(10.))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(p.accent_border)
            .bg(p.surface_raised)
            .shadow(vec![BoxShadow {
                color: p.accent_border.opacity(0.2),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(2.),
                inset: false,
            }])
            .fs_sm()
            .semibold()
            .text_color(p.foreground)
            .when(self.disabled, |this| this.opacity(0.6))
            .child(icon_sized(T::ICON, 16., p.foreground_muted))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .when_some(ghost, |this, tail| {
                        this.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(div().invisible().child(draft.clone()))
                                .child(div().text_color(p.foreground_faint).child(tail)),
                        )
                    })
                    .child(bare_input(input, Size::XSmall, 13., 16., self.disabled)),
            )
    }

    fn render_list(&self, cx: &mut Context<Self>) -> SmoothScroll {
        let p = cx.palette().clone();
        let candidates = self.candidates(cx);
        let active = self.active.min(candidates.len().saturating_sub(1));
        let entity = cx.entity().downgrade();
        div()
            .id("picker-list")
            .occlude()
            .absolute()
            .top_full()
            .left_0()
            .w_full()
            .mt_1()
            .max_h(px(224.))
            .overflow_y_scroll()
            .smooth_scroll(None)
            .p_1()
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(p.border)
            .bg(p.surface_raised)
            .text_color(p.foreground)
            .shadow(vec![BoxShadow {
                color: black().opacity(0.5),
                offset: point(px(0.), px(4.)),
                blur_radius: px(12.),
                spread_radius: px(-2.),
                inset: false,
            }])
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(
                canvas(
                    move |bounds, _, cx| {
                        entity
                            .update(cx, |this, _| this.list_bounds = Some(bounds))
                            .ok();
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .children(candidates.into_iter().enumerate().map(|(index, item)| {
                let hover_bg = p.surface_raised;
                item.option(cx)
                    .id(SharedString::from(format!("picker-option-{}", item.key())))
                    .flex()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .px_2()
                    .py(px(6.))
                    .rounded(px(RADIUS_SM))
                    .fs_sm()
                    .when(index == active, |this| this.bg(p.surface_raised))
                    .hover(move |style| style.bg(hover_bg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.pick(item.clone(), window, cx);
                        }),
                    )
            }))
    }
}

impl<T: PickerItem> Render for Picker<T> {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let disabled = self.disabled;
        let chips: Vec<AnyElement> = self
            .value
            .clone()
            .into_iter()
            .map(|item| {
                let key = item.key().to_owned();
                let faint = p.foreground_faint;
                let hover = p.foreground;
                item.chip(cx)
                    .when(disabled, |this| this.opacity(0.6))
                    .child(
                        div()
                            .id(SharedString::from(format!("picker-remove-{key}")))
                            .text_color(faint)
                            .when(!disabled, |this| {
                                this.cursor_pointer()
                                    .hover(move |style| style.text_color(hover))
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| this.remove(&key, cx)),
                                    )
                            })
                            .child(crate::ui::icon("x").size(px(14.))),
                    )
                    .into_any_element()
            })
            .collect();
        let open = self.input.as_ref().map(|(input, _)| input.clone());
        let list_open = open.is_some() && !self.candidates(cx).is_empty();
        let root = div()
            .relative()
            .w(px(PICKER_WIDTH))
            .max_w_full()
            .map(|this| match &open {
                Some(input) => this
                    .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                        if this.move_active(1, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                        if this.move_active(-1, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                        if this.accept(window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .capture_action(cx.listener(|this, _: &MoveRight, window, cx| {
                        if this.accept(window, cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                        cx.stop_propagation();
                        let suggestion = this.suggestion(cx);
                        // A free-form picker adds what was typed unless the
                        // arrows chose a suggestion, so a near match never
                        // silently replaces it.
                        match suggestion {
                            Some(item) if this.navigated || !T::FREE_FORM => {
                                this.pick(item, window, cx)
                            }
                            _ if T::FREE_FORM => {
                                let draft = this.draft(cx);
                                this.commit_draft(&draft, window, cx);
                            }
                            _ => {}
                        }
                    }))
                    .capture_action(cx.listener(|this, _: &Backspace, _, cx| {
                        if T::FREE_FORM && this.draft(cx).is_empty() && !this.value.is_empty() {
                            cx.stop_propagation();
                            this.value.pop();
                            cx.emit(PickerEvent::Changed);
                            cx.notify();
                        }
                    }))
                    .capture_action(cx.listener(|this, _: &Escape, _, cx| {
                        cx.stop_propagation();
                        this.close(cx);
                    }))
                    .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        let in_list = this
                            .list_bounds
                            .is_some_and(|bounds| bounds.contains(&event.position));
                        if !in_list {
                            this.close(cx);
                        }
                    }))
                    .child(self.render_input(input, cx))
                    .when(list_open, |this| {
                        this.child(deferred(self.render_list(cx)).with_priority(1))
                    }),
                None => this.child(
                    trigger(T::ICON, T::trigger_label(), disabled, cx).when(!disabled, |this| {
                        this.on_click(cx.listener(|this, _, window, cx| this.open(window, cx)))
                    }),
                ),
            });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .children(chips)
            .child(root)
    }
}

/// `PickerChipTrigger`: a full-width chip with an icon, a label, and a
/// chevron; also the game picker's resting state.
pub fn trigger(
    icon_name: &str,
    label: impl Into<SharedString>,
    disabled: bool,
    cx: &App,
) -> Stateful<Div> {
    let p = cx.palette().clone();
    crate::ui::chip(
        SharedString::from(format!("picker-trigger-{icon_name}")),
        false,
        cx,
    )
    .w_full()
    .justify_start()
    .when(disabled, |this| this.opacity(0.5))
    .child(crate::ui::icon(icon_name).size(px(16.)))
    .child(div().flex_1().min_w_0().truncate().child(label.into()))
    .child(icon_sized("chevron-right", 16., p.foreground_faint))
}

/// The rest of `completion` after what was typed (`completionTail`).
fn completion_tail(value: &str, completion: &str) -> String {
    if value.is_empty() {
        return completion.to_owned();
    }
    let prefix: String = completion.chars().take(value.chars().count()).collect();
    if prefix.to_lowercase() != value.to_lowercase() {
        return String::new();
    }
    completion[prefix.len()..].to_owned()
}
