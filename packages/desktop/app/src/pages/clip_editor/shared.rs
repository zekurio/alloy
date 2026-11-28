//! What the two library editors share (`library-editor-shared.tsx`,
//! `library-entry-navigation.tsx`, `library-file-location.tsx`,
//! `library-handoff-poster.tsx`, `use-clip-metadata-draft.ts`,
//! `clip-fields.tsx`, `FeedbackButton`, `useActionFeedback`).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::api::UserSummary;
use crate::components::metadata::ClipMetadataDraft;
use crate::format;
use crate::i18n::t;
use crate::pages::library::actions::{self, DeleteDialog};
use crate::pages::library::cards;
use crate::pages::library::data::{LibraryEntry, LibraryItem};
use crate::router::Route;
use crate::shell::{self, LeaveGuard, Proceed};
use crate::theme::ActivePalette;
use crate::ui::dialog::{self, ModalView};
use crate::ui::menu::{Menu, MenuAlign, MenuEntry};
use crate::ui::toast;
use crate::ui::{
    Button, Callback, EmptySize, RADIUS_LG, RADIUS_MD, TextScale, chip, empty_state_with, icon,
    spinner,
};

/// How long "Saved" and the like show before the button settles.
const SUCCESS_DURATION: Duration = Duration::from_millis(1_400);
const HANDOFF_POSTER_TTL: Duration = Duration::from_secs(10);
/// Clips without a game live under this group in clip links.
const UNCATEGORISED_GAME_SLUG: &str = "uncategorised";

/// `absoluteClipHref`.
pub fn clip_link(origin: &url::Url, game_slug: Option<&str>, clip_id: &str) -> String {
    let path = format!(
        "/games/{}/clips/{}",
        crate::api::segment(game_slug.unwrap_or(UNCATEGORISED_GAME_SLUG)),
        crate::api::segment(clip_id)
    );
    origin
        .join(&path)
        .map(|url| url.to_string())
        .unwrap_or(path)
}

/// What a draft is measured against (`ClipMetadataBaseline`).
#[derive(Clone, Debug, PartialEq)]
pub struct Baseline {
    pub title: String,
    pub description: String,
    pub game_id: Option<String>,
    pub mention_ids: Vec<String>,
    pub tags: Vec<String>,
}

/// A draft's normalized values, validity, and per-field changes
/// (`useClipMetadataDraft`).
pub struct DraftState {
    pub title: String,
    pub description: String,
    pub mention_ids: Vec<String>,
    pub title_invalid: bool,
    pub title_changed: bool,
    pub description_changed: bool,
    pub game_changed: bool,
    pub mentions_changed: bool,
    pub tags_changed: bool,
}

impl DraftState {
    pub fn new(draft: &ClipMetadataDraft, baseline: &Baseline) -> Self {
        let title = draft.title.trim().to_owned();
        let description = draft.description.trim().to_owned();
        let mention_ids: Vec<String> = draft.mentions.iter().map(|user| user.id.clone()).collect();
        Self {
            // An empty title is invalid rather than a savable change, so
            // "dirty" keeps meaning "has pending edits".
            title_changed: !title.is_empty() && title != baseline.title.trim(),
            description_changed: description != baseline.description.trim(),
            game_changed: draft.game.as_ref().map(|game| &game.id) != baseline.game_id.as_ref(),
            mentions_changed: !same_set(&mention_ids, &baseline.mention_ids),
            tags_changed: !same_set(&draft.tags, &baseline.tags),
            title_invalid: title.is_empty(),
            title,
            description,
            mention_ids,
        }
    }

    pub fn dirty(&self) -> bool {
        self.title_changed
            || self.description_changed
            || self.game_changed
            || self.mentions_changed
            || self.tags_changed
    }
}

fn same_set(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && {
        let set: HashSet<&String> = a.iter().collect();
        b.iter().all(|value| set.contains(value))
    }
}

/// `usersFromCaptureMentions`: capture drafts store no display name.
pub fn users_from_capture_mentions(item: &LibraryItem) -> Vec<UserSummary> {
    item.mentions
        .iter()
        .map(|mention| UserSummary {
            id: mention.id.clone(),
            username: mention.username.clone(),
            display_name: None,
            image: mention.image.clone(),
        })
        .collect()
}

/// `useActionFeedback`'s state.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Feedback {
    #[default]
    Idle,
    Pending,
    Success,
    Error,
}

#[derive(Default)]
pub struct ActionFeedback {
    pub state: Feedback,
    generation: u64,
}

impl ActionFeedback {
    pub fn pending(&self) -> bool {
        self.state == Feedback::Pending
    }
}

/// Runs `task` behind the feedback `field` picks (`useActionFeedback().run`):
/// pending, then success for a moment, or the error state until the next
/// run with the message in a toast. `Ok(false)` means cancelled and returns
/// to idle.
pub fn run_feedback<V: 'static>(
    view: &mut V,
    field: fn(&mut V) -> &mut ActionFeedback,
    task: Task<Result<bool, String>>,
    cx: &mut Context<V>,
) {
    let feedback = field(view);
    feedback.generation += 1;
    feedback.state = Feedback::Pending;
    let generation = feedback.generation;
    cx.notify();
    cx.spawn(async move |this, cx| {
        let result = task.await;
        let succeeded = this
            .update(cx, |view, cx| {
                let feedback = field(view);
                if feedback.generation != generation {
                    return false;
                }
                feedback.state = match result {
                    Ok(true) => Feedback::Success,
                    Ok(false) => Feedback::Idle,
                    Err(message) => {
                        toast::error(message, cx);
                        Feedback::Error
                    }
                };
                cx.notify();
                feedback.state == Feedback::Success
            })
            .unwrap_or(false);
        if succeeded {
            cx.background_executor().timer(SUCCESS_DURATION).await;
            this.update(cx, |view, cx| {
                let feedback = field(view);
                if feedback.generation == generation {
                    feedback.state = Feedback::Idle;
                    cx.notify();
                }
            })
            .ok();
        }
    })
    .detach();
}

/// The error a failed bridge or API call reports, or `fallback`
/// (`errorMessage`).
pub fn error_message(error: &anyhow::Error, fallback: SharedString) -> String {
    let message = error.to_string();
    if message.trim().is_empty() {
        fallback.to_string()
    } else {
        message
    }
}

/// A `FeedbackButton`'s icon and label for its state.
pub fn feedback_face(
    state: &Feedback,
    icon_name: &'static str,
    label: SharedString,
    pending_label: SharedString,
    success_label: SharedString,
) -> (Option<&'static str>, SharedString) {
    match state {
        Feedback::Idle => (Some(icon_name), label),
        Feedback::Pending => (None, pending_label),
        Feedback::Success => (Some("check"), success_label),
        Feedback::Error => (Some("circle-alert"), t("Try again")),
    }
}

/// The primary action of the editors' sheet footers: a primary
/// `FeedbackButton` joined to a chevron that opens more options above it.
#[derive(IntoElement)]
pub struct SplitButton {
    pub id: &'static str,
    pub icon: Option<&'static str>,
    pub label: SharedString,
    pub disabled: bool,
    pub on_click: Callback,
    pub menu_disabled: bool,
    pub menu_open: bool,
    pub on_toggle: Callback,
    pub on_dismiss: Callback,
    pub entries: Vec<MenuEntry>,
}

impl RenderOnce for SplitButton {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = cx.palette().clone();
        let part = |id: SharedString, disabled: bool| {
            let hover = p.accent_hover;
            let active = p.accent_active;
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .gap_2()
                .h(px(32.))
                .border_1()
                .border_color(p.accent)
                .bg(p.accent)
                .text_color(p.accent_foreground)
                .font_weight(FontWeight::SEMIBOLD)
                .fs_sm()
                .whitespace_nowrap()
                .when(disabled, |this| this.opacity(0.4))
                .when(!disabled, |this| {
                    this.cursor_pointer()
                        .hover(move |style| style.bg(hover).border_color(hover))
                        .active(move |style| style.bg(active))
                })
        };
        let on_click = self.on_click.clone();
        let on_toggle = self.on_toggle.clone();
        let on_dismiss = self.on_dismiss.clone();
        div()
            .flex()
            .items_center()
            .child(
                part(SharedString::from(self.id), self.disabled)
                    .px_4()
                    .rounded_l(px(RADIUS_LG))
                    .child(match self.icon {
                        Some(name) => icon(name).size(px(14.)).into_any_element(),
                        None => spinner(14., p.accent_foreground).into_any_element(),
                    })
                    .child(self.label)
                    .when(!self.disabled, |this| {
                        this.on_click(move |_, window, cx| on_click(window, cx))
                    }),
            )
            .child(
                div()
                    .relative()
                    .child(
                        part(
                            SharedString::from(format!("{}-more", self.id)),
                            self.menu_disabled,
                        )
                        .w(px(32.))
                        .rounded_r(px(RADIUS_LG))
                        .border_l_1()
                        .border_color(p.accent_hover)
                        .child(icon("chevron-up").size(px(14.)))
                        .when(!self.menu_disabled, |this| {
                            this.on_click(move |_, window, cx| on_toggle(window, cx))
                        }),
                    )
                    .when(self.menu_open, |this| {
                        this.child(
                            Menu::new(
                                SharedString::from(format!("{}-menu", self.id)),
                                move |window, cx| on_dismiss(window, cx),
                            )
                            .above()
                            .align(MenuAlign::End)
                            .min_width(208.)
                            .entries(self.entries),
                        )
                    }),
            )
    }
}

/// The route an entry opens in (`useNavigateToLibraryEntry`).
pub fn entry_route(entry: &LibraryEntry) -> Route {
    match entry {
        LibraryEntry::Local { item } => Route::LibraryCapture {
            id: item.item.id.clone(),
        },
        LibraryEntry::Cloud { row, .. } => Route::LibraryClip { id: row.id.clone() },
    }
}

/// The stage's previous/next arrow (`LibraryEntryNavButton`). Moving on
/// replaces the history entry and asks first about unsaved edits.
pub fn nav_button(left: bool, target: Option<&LibraryEntry>) -> Option<AnyElement> {
    let route = entry_route(target?);
    let label = if left {
        t("Previous library item")
    } else {
        t("Next library item")
    };
    Some(
        div()
            .id(if left { "library-prev" } else { "library-next" })
            .absolute()
            .top(relative(0.5))
            .mt(px(-24.))
            .map(|this| if left { this.left_2() } else { this.right_2() })
            .flex()
            .items_center()
            .justify_center()
            .size(px(48.))
            .cursor_pointer()
            .text_color(white().opacity(0.7))
            .hover(|style| style.text_color(white()))
            .child(
                icon(if left {
                    "chevron-left"
                } else {
                    "chevron-right"
                })
                .size(px(32.)),
            )
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            .on_click(move |_, window, cx| shell::redirect(route.clone(), window, cx))
            .into_any_element(),
    )
}

/// The editors' keyboard shortcuts (`useLibraryEditorShortcuts`).
pub enum Shortcut {
    TogglePlayback,
    Previous,
    Next,
    Delete,
}

/// The shortcut `event` asks for. Leaving shortcuts are ignored while edits
/// are unsaved, so a stray key never opens the unsaved-edits prompt.
pub fn shortcut(event: &KeyDownEvent, unsaved: bool) -> Option<Shortcut> {
    let modifiers = event.keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform {
        return None;
    }
    match event.keystroke.key.as_str() {
        "space" => Some(Shortcut::TogglePlayback),
        _ if unsaved => None,
        "left" => Some(Shortcut::Previous),
        "right" => Some(Shortcut::Next),
        "delete" => Some(Shortcut::Delete),
        _ => None,
    }
}

/// Asks before the editor is left with unsaved edits
/// (`LibraryEditorLeaveGuard`). Installed after the page is up, since the
/// shell is still building it when the editor is created.
pub fn install_leave_guard<V: 'static>(
    editor: WeakEntity<V>,
    blocks: fn(&V, &App) -> bool,
    cx: &mut App,
) {
    cx.defer(move |cx| {
        let guard = LeaveGuard {
            blocks: Rc::new(move |cx| {
                editor
                    .upgrade()
                    .is_some_and(|editor| blocks(editor.read(cx), cx))
            }),
            confirm: Rc::new(|proceed, window, cx| {
                let view = cx.new(|_| LeaveDialog {
                    proceed: Some(proceed),
                });
                dialog::open(view, window, cx);
            }),
        };
        shell::set_leave_guard(Some(guard), cx);
    });
}

/// Leaves the editor on purpose (Cancel, or after a save, publish, or
/// delete), skipping the unsaved-edits prompt.
pub fn leave_to(route: Route, replace: bool, window: &mut Window, cx: &mut App) {
    shell::set_leave_guard(None, cx);
    if replace {
        shell::redirect(route, window, cx);
    } else {
        shell::navigate(route, window, cx);
    }
}

struct LeaveDialog {
    proceed: Option<Proceed>,
}

impl ModalView for LeaveDialog {}

impl Render for LeaveDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let id = cx.entity_id();
        dialog::panel(384., cx)
            .rounded(px(12.))
            .border_color(p.border.opacity(0.8))
            .p_4()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .fs_base()
                            .medium()
                            .child(t("You have unsaved changes.")),
                    )
                    .child(
                        div()
                            .fs_sm()
                            .text_color(p.foreground_dim)
                            .child(t("Leave without saving? Your edits will be lost.")),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("leave-keep")
                            .outline()
                            .label(t("Keep editing"))
                            .on_click(move |_, window, cx| dialog::close(id, window, cx)),
                    )
                    .child(
                        Button::new("leave-discard")
                            .destructive()
                            .label(t("Discard changes"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                dialog::close(id, window, cx);
                                if let Some(proceed) = this.proceed.take() {
                                    proceed(window, cx);
                                }
                            })),
                    ),
            )
    }
}

/// `BackToLibraryButton`.
pub fn back_to_library() -> AnyElement {
    Button::new("back-to-library")
        .secondary()
        .icon("arrow-left")
        .label(t("Back to library"))
        .on_click(|_, window, cx| shell::navigate(Route::Library, window, cx))
        .into_any_element()
}

/// A full-page editor state with a way back (`EmptyState` + back button).
pub fn editor_message(
    icon_name: &str,
    title: SharedString,
    hint: Option<SharedString>,
    cx: &App,
) -> Div {
    div().flex().flex_col().size_full().child(empty_state_with(
        icon_name,
        title,
        hint,
        Some(back_to_library()),
        EmptySize::Lg,
        cx,
    ))
}

/// The page: the stage column and the 400px sheet (`lg:grid-cols-
/// [minmax(0,1fr)_400px]`).
pub fn editor_layout(stage: Vec<AnyElement>, sheet: impl IntoElement) -> Div {
    div()
        .flex()
        .size_full()
        .min_h_0()
        .gap_6()
        .p_6()
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .gap_3()
                .children(stage),
        )
        .child(sheet)
}

/// The sheet's card (`Card tone="surface"`).
pub fn sheet(cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(400.))
        .min_h_0()
        .overflow_hidden()
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(p.border)
        .bg(p.surface.opacity(0.6))
        .text_color(p.foreground)
}

/// `ClipMetadataSection`: a small label over its controls.
pub fn metadata_section(label: SharedString, content: impl IntoElement, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .fs_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.foreground_muted)
                .child(label),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(content),
        )
}

/// The sheet footer's top border and spacing.
pub fn footer(cx: &App) -> Div {
    div()
        .mt_auto()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .pt_4()
        .border_t_1()
        .border_color(cx.palette().border)
}

/// The location menu's delete item (`LocationDeleteAction`).
pub struct LocationDelete {
    pub disabled: bool,
    pub label: SharedString,
    pub pending: bool,
    pub pending_label: SharedString,
    pub on_select: Callback,
}

/// `LocationMenu`'s contents.
pub struct Location {
    pub label: SharedString,
    pub icon: &'static str,
    pub size_bytes: Option<u64>,
    pub local: Option<LibraryItem>,
    pub allow_remove_local: bool,
    pub download: Option<MenuEntry>,
    pub delete: Option<LocationDelete>,
}

/// The "File Location" section (`LocalFileLocation`, `ClipFileLocation`):
/// a chip naming where the file lives and its size, opening a menu to
/// reveal it, remove the local copy, download it, or delete it.
pub fn file_location(
    location: Location,
    open: bool,
    on_toggle: impl Fn(&mut Window, &mut App) + 'static,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let p = cx.palette().clone();
    let mut entries = Vec::new();
    match (&location.local, location.download) {
        (Some(local), download) => {
            let reveal_id = local.id.clone();
            entries.push(
                MenuEntry::item("location-reveal", t("Reveal in folder"), move |_, cx| {
                    actions::reveal(reveal_id.clone(), cx)
                })
                .icon("folder-open"),
            );
            if location.allow_remove_local {
                let local = local.clone();
                entries.push(
                    MenuEntry::item(
                        "location-remove-local",
                        t("Remove local copy"),
                        move |window, cx| remove_local_copy(local.clone(), window, cx),
                    )
                    .icon("trash")
                    .destructive(),
                );
            }
            if let Some(download) = download {
                entries.push(MenuEntry::Separator);
                entries.push(download);
            }
        }
        (None, Some(download)) => entries.push(download),
        (None, None) => entries.push(
            MenuEntry::item("location-server-only", t("Server only"), |_, _| {})
                .icon("cloud")
                .disabled(true),
        ),
    }
    if let Some(delete) = location.delete {
        let on_select = delete.on_select.clone();
        entries.push(MenuEntry::Separator);
        entries.push(
            MenuEntry::item(
                "location-delete",
                if delete.pending {
                    delete.pending_label
                } else {
                    delete.label
                },
                move |window, cx| on_select(window, cx),
            )
            .icon("trash")
            .destructive()
            .disabled(delete.disabled),
        );
    }
    let size = location.size_bytes.filter(|size| *size > 0);
    metadata_section(
        t("File Location"),
        div()
            .relative()
            .max_w_full()
            .child(
                chip("file-location", false, cx)
                    .max_w_full()
                    .justify_start()
                    .child(icon(location.icon).size(px(16.)))
                    .child(div().min_w_0().truncate().child(location.label))
                    .when_some(size, |this, size| {
                        this.child(
                            div()
                                .font_weight(FontWeight::NORMAL)
                                .text_color(p.foreground_faint)
                                .child(format!("({})", format::bytes(size))),
                        )
                    })
                    .child(
                        icon("chevron-down")
                            .size(px(16.))
                            .text_color(p.foreground_faint),
                    )
                    .on_click(move |_, window, cx| on_toggle(window, cx)),
            )
            .when(open, |this| {
                this.child(
                    Menu::new("file-location-menu", on_dismiss)
                        .align(MenuAlign::Start)
                        .min_width(224.)
                        .entries(entries),
                )
            }),
        cx,
    )
}

/// The "Remove the local copy?" confirmation; the server clip stays.
fn remove_local_copy(item: LibraryItem, window: &mut Window, cx: &mut App) {
    DeleteDialog::open(
        t("Remove the local copy?"),
        t("The file will be moved to your system trash. The server clip will remain available."),
        t("Remove local copy"),
        t("Removing..."),
        None,
        move |_, _, cx| {
            let delete = actions::delete_local_copy(item.id.clone(), cx);
            cx.spawn(async move |_| {
                delete.await.map_err(|error| {
                    log::warn!("[library] Failed to remove local clip copy: {error:#}");
                    t("Couldn't remove the local copy").to_string()
                })
            })
        },
        window,
        cx,
    );
}

/// A poster one editor hands the next, shown until its player paints
/// (`LibraryHandoffPoster`).
#[derive(Clone, Debug)]
pub struct HandoffPoster {
    pub src: Option<String>,
    pub blurhash: Option<String>,
    pub seed: String,
}

#[derive(Default)]
struct HandoffPosters(HashMap<String, (HandoffPoster, Instant)>);

impl Global for HandoffPosters {}

/// `setLibraryHandoffPoster`.
pub fn set_handoff_poster(capture_id: &str, poster: HandoffPoster, cx: &mut App) {
    if poster.src.is_none() && poster.blurhash.is_none() {
        return;
    }
    cx.default_global::<HandoffPosters>().0.insert(
        capture_id.to_owned(),
        (poster, Instant::now() + HANDOFF_POSTER_TTL),
    );
}

/// The poster handed to `capture_id`, if it is still fresh.
pub fn handoff_poster(capture_id: &str, cx: &mut App) -> Option<HandoffPoster> {
    let posters = cx.default_global::<HandoffPosters>();
    posters
        .0
        .retain(|_, (_, expires)| *expires > Instant::now());
    posters.0.get(capture_id).map(|(poster, _)| poster.clone())
}

/// Drops the poster once the frame it stood in for is up.
pub fn clear_handoff_poster(capture_id: &str, cx: &mut App) {
    cx.default_global::<HandoffPosters>().0.remove(capture_id);
}

/// `LibraryHandoffPosterOverlay` and `ClipEditorPreviewPlaceholder`: the
/// poster over the blurhash over the seeded gradient, filling the stage.
pub fn poster_fill(poster: &HandoffPoster, cx: &mut App) -> Div {
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .rounded(px(RADIUS_MD))
        .child(cards::thumb(
            std::slice::from_ref(&poster.src),
            std::slice::from_ref(&poster.blurhash),
            &poster.seed,
            cx,
        ))
}
