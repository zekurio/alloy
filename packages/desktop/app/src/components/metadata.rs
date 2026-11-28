//! The clip metadata form (`ClipMetadataEditor`): title, description, game,
//! people, and hashtags, used by the upload editor, the import dialog, and
//! the library editor's details panel. Also the clip field rules
//! (`lib/clip-fields.tsx`).

pub mod pickers;

use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{Sizable as _, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use self::pickers::{PICKER_WIDTH, Picker, PickerEvent, trigger};
use crate::api::{GameRef, Privacy, UserSummary};
use crate::components::game_picker::{
    GameCombobox, GameComboboxEvent, GameComboboxStyle, game_icon_url,
};
use crate::i18n::t;
use crate::theme::ActivePalette;
use crate::ui::{TextScale, game_icon, icon_sized};

/// `CLIP_TITLE_MAX_LENGTH`.
pub const CLIP_TITLE_MAX: usize = 100;
/// `CLIP_DESCRIPTION_MAX_LENGTH`.
pub const CLIP_DESCRIPTION_MAX: usize = 2000;
/// `CLIP_TAG_MAX_LENGTH`.
const CLIP_TAG_MAX: usize = 50;
/// `CLIP_TAGS_MAX`.
const CLIP_TAGS_MAX: usize = 10;

/// `normalizeClipTitle`.
pub fn normalize_title(value: &str) -> String {
    value.trim().to_owned()
}

/// A bare, canonical hashtag: no leading `#`, letters, digits, and `_`
/// only, lowercase (`sanitizeTag`).
pub fn sanitize_tag(value: &str) -> String {
    value
        .trim_start_matches('#')
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_')
        .flat_map(char::to_lowercase)
        .take(CLIP_TAG_MAX)
        .collect()
}

/// Sanitized, deduplicated, and capped hashtags (`normalizeTags`).
pub fn normalize_tags<'a>(values: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for tag in values.into_iter().map(sanitize_tag) {
        if !tag.is_empty() && !tags.contains(&tag) {
            tags.push(tag);
            if tags.len() >= CLIP_TAGS_MAX {
                break;
            }
        }
    }
    tags
}

/// A free-form hashtag string ("#ace #ranked"), as the desktop capture
/// store keeps it, as canonical tags (`parseTagString`).
pub fn parse_tag_string(value: &str) -> Vec<String> {
    normalize_tags(value.split(|c: char| c.is_whitespace() || c == ','))
}

/// Tags as the space-separated string the capture store keeps
/// (`formatTags`).
pub fn format_tags(tags: &[String]) -> String {
    tags.join(" ")
}

/// A borderless single-line input set like a bare `<input>`: its text
/// starts at its left edge in the given size. gpui-component otherwise pads
/// it and picks its own text size. Its height follows `size` (`Small` is
/// 24px, `XSmall` 20px), which a plain height doesn't override.
pub fn bare_input(
    state: &Entity<InputState>,
    size: Size,
    text_size: f32,
    line_height: f32,
    disabled: bool,
) -> Input {
    Input::new(state)
        .appearance(false)
        .disabled(disabled)
        .with_size(size)
        .px_0()
        .py_0()
        .text_size(px(text_size))
        .line_height(px(line_height))
}

/// A privacy setting's icon and label (`PRIVACY_BY_VALUE`).
pub fn privacy_option(privacy: Privacy) -> (&'static str, SharedString) {
    match privacy {
        Privacy::Public => ("globe", t("Public")),
        Privacy::Unlisted => ("link-2", t("Unlisted")),
        Privacy::Private => ("lock", t("Private")),
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipMetadataDraft {
    pub title: String,
    pub description: String,
    pub game: Option<GameRef>,
    pub mentions: Vec<UserSummary>,
    pub tags: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MetadataOptions {
    /// Show the hashtag picker (uploaded clips; local drafts have none).
    pub show_tags: bool,
    pub disabled: bool,
    /// Open the game picker on mount (`autoFocusGame`).
    pub focus_game: bool,
}

pub enum MetadataEvent {
    Changed,
}

pub struct ClipMetadataEditor {
    draft: ClipMetadataDraft,
    options: MetadataOptions,
    title_invalid: bool,
    game_invalid: bool,
    title: Entity<InputState>,
    description: Entity<TextareaState>,
    /// The game search while the game chip is being edited
    /// (`GamePickerChip`).
    game: Option<(Entity<GameCombobox>, Subscription)>,
    people: Entity<Picker<UserSummary>>,
    tags: Entity<Picker<String>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<MetadataEvent> for ClipMetadataEditor {}

impl ClipMetadataEditor {
    pub fn new(
        draft: ClipMetadataDraft,
        options: MetadataOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("Untitled"))
                .default_value(draft.title.clone())
                .validate(|value, _| value.chars().count() <= CLIP_TITLE_MAX)
        });
        let description = cx.new(|cx| {
            TextareaState::new(window, cx)
                // `field-sizing-content`: one line until it holds more.
                .auto_grow(1, 12)
                .placeholder(t("Add a description…"))
                .default_value(draft.description.clone())
        });
        let people = cx.new(|_| Picker::new(draft.mentions.clone()));
        let tags = cx.new(|_| Picker::new(draft.tags.clone()));
        let subscriptions = vec![
            cx.subscribe_in(&title, window, |this, title, event, _, cx| {
                if let InputEvent::Change = event {
                    this.draft.title = title.read(cx).value().to_string();
                    cx.emit(MetadataEvent::Changed);
                }
            }),
            cx.subscribe_in(
                &description,
                window,
                |this, description, event, window, cx| {
                    if let InputEvent::Change = event {
                        let value = description.read(cx).value().to_string();
                        let value = if value.chars().count() > CLIP_DESCRIPTION_MAX {
                            // `maxLength`: the textarea can't take more.
                            let kept: String = value.chars().take(CLIP_DESCRIPTION_MAX).collect();
                            description
                                .update(cx, |input, cx| input.set_value(kept.clone(), window, cx));
                            kept
                        } else {
                            value
                        };
                        this.draft.description = value;
                        cx.emit(MetadataEvent::Changed);
                    }
                },
            ),
            cx.subscribe(&people, |this, people, PickerEvent::Changed, cx| {
                this.draft.mentions = people.read(cx).value().to_vec();
                cx.emit(MetadataEvent::Changed);
                cx.notify();
            }),
            cx.subscribe(&tags, |this, tags, PickerEvent::Changed, cx| {
                this.draft.tags = tags.read(cx).value().to_vec();
                cx.emit(MetadataEvent::Changed);
                cx.notify();
            }),
        ];
        let mut editor = Self {
            draft,
            options,
            title_invalid: false,
            game_invalid: false,
            title,
            description,
            game: None,
            people,
            tags,
            _subscriptions: subscriptions,
        };
        editor.apply_disabled(options.disabled, cx);
        // A prompted editor opens the game picker once, when no game is set.
        if options.focus_game && !options.disabled && editor.draft.game.is_none() {
            cx.defer_in(window, |this, window, cx| this.edit_game(window, cx));
        }
        editor
    }

    pub fn draft(&self) -> &ClipMetadataDraft {
        &self.draft
    }

    pub fn set_draft(
        &mut self,
        draft: ClipMetadataDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if draft.title != self.draft.title {
            self.title.update(cx, |input, cx| {
                input.set_value(draft.title.clone(), window, cx)
            });
        }
        if draft.description != self.draft.description {
            self.description.update(cx, |input, cx| {
                input.set_value(draft.description.clone(), window, cx)
            });
        }
        if let Some((game, _)) = &self.game {
            game.update(cx, |game, cx| {
                game.set_value(draft.game.clone(), window, cx)
            });
        }
        self.people.update(cx, |people, cx| {
            people.set_value(draft.mentions.clone(), cx)
        });
        self.tags
            .update(cx, |tags, cx| tags.set_value(draft.tags.clone(), cx));
        self.draft = draft;
        cx.notify();
    }

    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.apply_disabled(disabled, cx);
        cx.notify();
    }

    /// Marks the title and game fields invalid (a failed submit).
    pub fn set_invalid(&mut self, title: bool, game: bool, cx: &mut Context<Self>) {
        self.title_invalid = title;
        self.game_invalid = game;
        let invalid = game && self.draft.game.is_none();
        if let Some((picker, _)) = &self.game {
            picker.update(cx, |picker, cx| picker.set_invalid(invalid, cx));
        }
        cx.notify();
    }

    fn apply_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.options.disabled = disabled;
        self.title
            .update(cx, |input, cx| input.set_disabled(disabled, cx));
        self.description
            .update(cx, |input, cx| input.set_disabled(disabled, cx));
        if let Some((game, _)) = &self.game {
            game.update(cx, |game, cx| game.set_disabled(disabled, cx));
        }
        self.people
            .update(cx, |people, cx| people.set_disabled(disabled, cx));
        self.tags
            .update(cx, |tags, cx| tags.set_disabled(disabled, cx));
    }

    fn edit_game(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let invalid = self.game_invalid && self.draft.game.is_none();
        let value = self.draft.game.clone();
        let picker = cx.new(|cx| {
            let mut picker = GameCombobox::new(
                value,
                t("Search game..."),
                GameComboboxStyle::Inline,
                false,
                window,
                cx,
            );
            picker.set_invalid(invalid, cx);
            picker
        });
        let subscription = cx.subscribe(&picker, |this, _, event, cx| {
            match event {
                GameComboboxEvent::Change(Some(game)) => {
                    this.draft.game = Some(GameRef::clone(game));
                    cx.emit(MetadataEvent::Changed);
                    this.game = None;
                }
                GameComboboxEvent::Change(None) => {}
                GameComboboxEvent::Dismiss => this.game = None,
            }
            cx.notify();
        });
        picker.update(cx, |picker, cx| picker.focus(window, cx));
        self.game = Some((picker, subscription));
        cx.notify();
    }

    /// The game chip (`GamePickerChip`): the picked game, or "Add game".
    fn render_game(&self, cx: &mut Context<Self>) -> AnyElement {
        if let Some((picker, _)) = &self.game {
            return div()
                .w(px(PICKER_WIDTH))
                .max_w_full()
                .child(picker.clone())
                .into_any_element();
        }
        let p = cx.palette().clone();
        let disabled = self.options.disabled;
        let invalid = self.game_invalid && self.draft.game.is_none();
        let chip = match &self.draft.game {
            Some(game) => {
                let icon = game_icon_url(game, cx);
                crate::ui::chip("game-chip", true, cx)
                    .w_full()
                    .justify_start()
                    .when(disabled, |this| this.opacity(0.5))
                    .child(game_icon(&game.name, icon.as_deref(), 16., cx))
                    .child(div().flex_1().min_w_0().truncate().child(game.name.clone()))
                    .child(icon_sized("chevron-right", 16., p.foreground_faint))
            }
            None => trigger("gamepad-2", t("Add game"), disabled, cx).when(invalid, |this| {
                let danger = p.danger;
                this.border_color(danger)
                    .text_color(danger)
                    .hover(move |style| style.border_color(danger).text_color(danger))
            }),
        };
        div()
            .w(px(PICKER_WIDTH))
            .max_w_full()
            .child(chip.when(!disabled, |this| {
                this.on_click(cx.listener(|this, _, window, cx| this.edit_game(window, cx)))
            }))
            .into_any_element()
    }
}

/// A labelled row of the form (`ClipMetadataSection`).
fn section(label: SharedString, content: impl IntoElement, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .fs_xs()
                .semibold()
                .text_color(cx.palette().foreground_muted)
                .child(label),
        )
        .child(content)
}

impl Render for ClipMetadataEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let disabled = self.options.disabled;
        let title_focused = self.title.read(cx).focus_handle(cx).is_focused(window);
        let description_focused = self
            .description
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let title_border = if self.title_invalid {
            p.danger
        } else if title_focused {
            p.border_strong
        } else {
            transparent_black()
        };
        let pencil = |id: &'static str, focused: bool, top: f32| {
            div()
                .absolute()
                .top(px(top))
                .right_0()
                .when(!focused, |this| this.invisible())
                .group_hover(id, |style| style.visible())
                .child(icon_sized("pencil", 16., p.foreground_faint))
        };
        div()
            .flex()
            .flex_col()
            .gap_5()
            .min_w_0()
            .child(
                div()
                    .group("metadata-title")
                    .relative()
                    .min_w_0()
                    .child(
                        div()
                            .w_full()
                            .pb(px(6.))
                            .pr_7()
                            .border_b_1()
                            .border_color(title_border)
                            .fs_lg()
                            .semibold()
                            .text_color(p.foreground)
                            .when(disabled, |this| this.opacity(0.6))
                            // `text-lg`.
                            .child(bare_input(&self.title, Size::Small, 18., 24., disabled)),
                    )
                    .when(!disabled, |this| {
                        this.child(pencil("metadata-title", title_focused, 2.))
                    }),
            )
            .child(
                div()
                    .group("metadata-description")
                    .relative()
                    .min_w_0()
                    .child(
                        // The smallest textarea still pads its text 4px
                        // on each side, which the margin takes back.
                        div()
                            .ml(px(-4.))
                            .pr(px(24.))
                            .text_color(p.foreground)
                            .when(disabled, |this| this.opacity(0.5))
                            .child(
                                // `text-sm leading-6`.
                                Textarea::new(&self.description)
                                    .appearance(false)
                                    .disabled(disabled)
                                    .with_size(Size::XSmall)
                                    .text_size(px(13.))
                                    .line_height(px(24.)),
                            ),
                    )
                    .when(!disabled, |this| {
                        this.child(pencil("metadata-description", description_focused, 0.))
                    }),
            )
            .child(section(t("Game"), self.render_game(cx), cx))
            .child(section(t("People"), self.people.clone(), cx))
            .when(self.options.show_tags, |this| {
                this.child(section(t("Hashtags"), self.tags.clone(), cx))
            })
    }
}
