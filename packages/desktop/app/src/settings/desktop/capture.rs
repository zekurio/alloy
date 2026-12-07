//! Settings › Desktop › Capture (`DesktopCapturePanel`): the recording mode
//! and agent (`ModeSection`), game rules (`AllowedGamesSection`,
//! `RuleGroup`), hotkeys (`HotkeysSection`, `GlobalShortcutsSection`),
//! notification sounds (`NotificationSoundsSection`), and the capture folder
//! (`DesktopStorageSettings`).

use std::collections::HashMap;

use alloy_host::recording_host::RecordingSettings;
use alloy_protocol::types::{
    RecordingAllowedGame, RecordingCaptureMode, RecordingGameProcess, RecordingStatus,
};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde::Deserialize;

use super::hotkey_input::HotkeyInput;
use super::{Recording, Scope, StorageInfo};
use crate::desktop::Desktop;
use crate::i18n::{t, tf};
use crate::settings::desktop as recording;
use crate::settings::panel::{
    Feedback, Popups, Row, feedback_button, icon_tile, list, list_item, loading, sections,
    subsection, text,
};
use crate::theme::ActivePalette;
use crate::ui::controls::{Select, SelectOption, Slider, Switch, Tone, callout, setting_rows};
use crate::ui::dialog::{self, ConfirmDialog, ModalView};
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::text_field::TextField;
use crate::ui::toast;
use crate::ui::{
    Button, ButtonSize, ButtonVariant, RADIUS_LG, RADIUS_MD, TextScale, icon_sized, spinner,
};

pub struct DesktopCapturePanel {
    restart: Feedback,
    shortcuts: Feedback,
    sounds: Vec<SoundOption>,
    /// Volume sliders being dragged, saved once on release.
    volumes: HashMap<Sound, f32>,
    popups: Popups,
}

impl DesktopCapturePanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        recording::load_storage(cx);
        let mut panel = Self {
            restart: Feedback::Idle,
            shortcuts: Feedback::Idle,
            sounds: Vec::new(),
            volumes: HashMap::new(),
            popups: Popups::default(),
        };
        panel.load_sounds(cx);
        panel
    }

    /// `listNotificationSounds`: the audio files in the shared sounds folder.
    fn load_sounds(&mut self, cx: &mut Context<Self>) {
        Recording::set_error(Scope::Sounds, None, cx);
        let request = Desktop::invoke("recording.listNotificationSounds", vec![], cx);
        cx.spawn(async move |this, cx| {
            let result = request
                .await
                .and_then(|value| Ok(serde_json::from_value::<Vec<SoundOption>>(value)?));
            this.update(cx, |this, cx| {
                match result {
                    Ok(sounds) => this.sounds = sounds,
                    Err(error) => {
                        let text = recording::message(
                            &error.to_string(),
                            "Couldn't load notification sounds.",
                        );
                        Recording::set_error(Scope::Sounds, Some(text), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn confirm_restart(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        ConfirmDialog::open(
            t("Restart the Alloy agent?"),
            t(
                "Active recording and replay buffering will stop while the capture component restarts.",
            ),
            t("Restart agent"),
            false,
            move |_, cx| {
                let task = recording::restart(cx);
                Feedback::run(view.clone(), |this: &mut Self| &mut this.restart, task, cx)
            },
            window,
            cx,
        );
    }

    /// `ModeSection` with the agent restart row.
    fn mode(
        &self,
        settings: &RecordingSettings,
        status: &RecordingStatus,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.palette().clone();
        let restart = if Recording::restarting(cx) {
            Feedback::Pending
        } else {
            self.restart.clone()
        };
        let replay = status.replay_active;
        subsection(t("Recording"), None, None, cx)
            .child(setting_rows(
                [
                    Row::new(t("Capture with Alloy"))
                        .description(t(
                            "Auto-detect a game or display and keep the replay buffer ready.",
                        ))
                        .control(
                            Switch::new("capture-enabled", settings.enabled)
                                .disabled(busy)
                                .on_change(|enabled, _, cx| {
                                    recording::update(cx, |next| next.enabled = enabled);
                                }),
                        )
                        .into_any_element(),
                    Row::new(t("Alloy agent"))
                        .description(t("Restart the capture component if recording gets stuck."))
                        .control(
                            feedback_button(
                                "restart-agent",
                                &restart,
                                "refresh-ccw",
                                t("Restart"),
                                t("Restarting..."),
                                t("Restarted"),
                                t("Try again"),
                            )
                            .secondary()
                            .small()
                            .disabled(busy)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.confirm_restart(window, cx)),
                            ),
                        )
                        .into_any_element(),
                ],
                cx,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded(px(RADIUS_MD))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.surface)
                    .fs_xs()
                    .text_color(if replay {
                        p.foreground_muted
                    } else {
                        p.foreground_dim
                    })
                    .child(div().flex_none().size(px(6.)).rounded_full().bg(if replay {
                        p.accent
                    } else {
                        p.foreground_dim
                    }))
                    .child(div().medium().child(status_label(settings, status))),
            )
            .into_any_element()
    }

    /// `AllowedGamesSection`.
    fn games(
        &self,
        settings: &RecordingSettings,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        subsection(
            t("Game detection"),
            text(t(
                "Alloy auto-detects games. Add manual rules when detection needs a nudge.",
            )),
            None,
            cx,
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .child(rule_group(
                    RuleMode::Allow,
                    &settings.allowed_games,
                    busy,
                    cx,
                ))
                .child(rule_group(RuleMode::Deny, &settings.denied_games, busy, cx)),
        )
        .into_any_element()
    }

    /// `HotkeysSection`: the recorder's own hotkeys, or where the desktop
    /// binds them (Linux), `GlobalShortcutsSection`.
    fn hotkeys(
        &self,
        settings: &RecordingSettings,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Wait for the host to say who binds the keys, so the other
        // platform's controls never flash.
        let state: Shortcuts =
            serde_json::from_value(cx.global::<Desktop>().shortcuts.clone()?).ok()?;
        let section = subsection(t("Hotkeys"), None, None, cx);
        if !state.supported {
            let row = |id: &'static str,
                       title: &str,
                       description: &str,
                       value: &str,
                       other: String,
                       taken: &'static str,
                       set: fn(&mut RecordingSettings, String)| {
                Row::new(t(title))
                    .description(t(description))
                    .control(
                        HotkeyInput::new(id, value.to_owned(), move |combo, _, cx| {
                            if !combo.is_empty() && combo == other {
                                toast::error(t(taken), cx);
                                return;
                            }
                            recording::update(cx, |next| set(next, combo));
                        })
                        .disabled(busy),
                    )
                    .into_any_element()
            };
            let hotkeys = &settings.hotkeys;
            return Some(
                section
                    .child(setting_rows(
                        [
                            row(
                                "hotkey-screenshot",
                                "Screenshot",
                                "Saves the current game or display as a PNG.",
                                &hotkeys.screenshot,
                                hotkeys.clip.clone(),
                                "This shortcut is already assigned to clips.",
                                |next, combo| next.hotkeys.screenshot = combo,
                            ),
                            row(
                                "hotkey-clip",
                                "Clip",
                                "Saves the configured replay buffer.",
                                &hotkeys.clip,
                                hotkeys.screenshot.clone(),
                                "This shortcut is already assigned to screenshots.",
                                |next, combo| next.hotkeys.clip = combo,
                            ),
                        ],
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        let pending = self.shortcuts.pending();
        let description = div().child(match &state.error {
            Some(error) => t(error),
            None if state.configurable => t("Your desktop owns these keys."),
            None => t("Your desktop owns these keys. Change them in its keyboard settings."),
        });
        let action = if state.error.is_some() {
            Some(
                Button::new("shortcuts-bind")
                    .secondary()
                    .small()
                    .icon("rotate-ccw")
                    .label(t("Set up again"))
                    .loading(pending)
                    .disabled(state.binding)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.run_shortcuts("recording.bindShortcuts", cx)
                    })),
            )
        } else {
            state.configurable.then(|| {
                Button::new("shortcuts-configure")
                    .secondary()
                    .small()
                    .label(t("Change in system settings"))
                    .trailing_icon("external-link")
                    .loading(pending || state.binding)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.run_shortcuts("recording.configureShortcuts", cx)
                    }))
            })
        };
        let mut row = Row::new(t("Screenshot and clip keys")).description(description);
        if let Some(action) = action {
            row = row.control(action);
        }
        Some(
            section
                .child(setting_rows([row.into_any_element()], cx))
                .when(state.error.is_some(), |this| {
                    // Where the desktop can't bind shortcuts, its own keyboard
                    // settings can run the app with an action instead.
                    this.child(
                        div().mt_3().fs_xs().text_color(cx.palette().foreground_dim).child(tf(
                            "Without a shortcut portal, bind {clip} and {screenshot} in your desktop's keyboard settings instead.",
                            &[
                                ("clip", &"alloy-desktop --action clip"),
                                ("screenshot", &"alloy-desktop --action screenshot"),
                            ],
                        )),
                    )
                })
                .into_any_element(),
        )
    }

    /// Binds the shortcuts again or opens the desktop's own settings for
    /// them; a bind answers with the new state.
    fn run_shortcuts(&mut self, operation: &'static str, cx: &mut Context<Self>) {
        let fallback = if operation == "recording.bindShortcuts" {
            "Couldn't set up the shortcuts with your desktop."
        } else {
            "Couldn't open your desktop's shortcut settings."
        };
        let request = Desktop::invoke(operation, vec![], cx);
        let task = cx.spawn(async move |_, cx| {
            let state = request.await.map_err(|error| {
                let text = recording::message(&error.to_string(), fallback);
                cx.update(|cx| toast::error(text.clone(), cx));
                text
            })?;
            if !state.is_null() {
                cx.update(|cx| {
                    cx.global_mut::<Desktop>().shortcuts = Some(state);
                    cx.refresh_windows();
                });
            }
            Ok(())
        });
        Feedback::run(
            cx.weak_entity(),
            |this: &mut Self| &mut this.shortcuts,
            task,
            cx,
        )
        .detach();
    }

    /// `NotificationSoundsSection`.
    fn sounds(
        &self,
        settings: &RecordingSettings,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rows = [Sound::ReplayBufferStarted, Sound::ClipSaved]
            .map(|sound| self.sound_row(sound, settings, busy, cx).into_any_element());
        subsection(t("Sounds"), None, None, cx)
            .child(setting_rows(rows, cx))
            .into_any_element()
    }

    /// `SoundCard`.
    fn sound_row(
        &self,
        sound: Sound,
        settings: &RecordingSettings,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Row {
        let p = cx.palette().clone();
        let (enabled, volume, path) = sound.settings(settings);
        // An empty path is the bundled default the shared folder is seeded
        // with; a path outside the folder shows as its own entry.
        let mut items = self.sounds.clone();
        if !path.is_empty() && !items.iter().any(|item| item.path == path) {
            items.push(SoundOption {
                name: file_name(&path).to_owned(),
                path: path.clone(),
            });
        }
        let selected = if path.is_empty() {
            items
                .iter()
                .find(|item| file_name(&item.name) == sound.default_file())
                .map(|item| item.path.clone())
                .unwrap_or_default()
        } else {
            path
        };
        let disabled = busy || !enabled;
        let volume = self.volumes.get(&sound).copied().unwrap_or(volume as f32);
        let select_id = sound.select_id();
        let view = cx.weak_entity();
        let line = |label: SharedString| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .when(disabled, |this| this.opacity(0.5))
                .child(
                    div()
                        .fs_xs()
                        .medium()
                        .text_color(p.foreground_dim)
                        .child(label),
                )
        };
        let effect = Select::new(
            select_id,
            (!selected.is_empty()).then(|| selected.clone()),
            self.popups.is_open(select_id),
        )
        .options(items.iter().map(|item| {
            SelectOption::new(
                item.path.clone(),
                file_name(if item.name.is_empty() {
                    &item.path
                } else {
                    &item.name
                })
                .to_owned(),
            )
        }))
        .placeholder(t("No sounds found"))
        .disabled(disabled)
        .width(px(192.))
        .on_toggle({
            let view = view.clone();
            move |_, cx| {
                view.update(cx, |this, cx| {
                    this.popups.toggle(select_id);
                    if this.popups.is_open(select_id) {
                        this.load_sounds(cx);
                    }
                    cx.notify();
                })
                .ok();
            }
        })
        .on_dismiss({
            let view = view.clone();
            move |_, cx| {
                view.update(cx, |this, cx| {
                    this.popups.dismiss(select_id);
                    cx.notify();
                })
                .ok();
            }
        })
        .on_select(move |path, _, cx| save_sound(sound, SoundPatch::Path(path), cx));
        Row::new(sound.title())
            .description(sound.description())
            .align_start()
            .control(
                Switch::new(SharedString::from(format!("{select_id}-enabled")), enabled)
                    .disabled(busy)
                    .on_change(move |enabled, _, cx| {
                        save_sound(sound, SoundPatch::Enabled(enabled), cx)
                    }),
            )
            .footer(
                line(t("Sound effect")).child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(effect)
                        .child(
                            Button::new(SharedString::from(format!("{select_id}-test")))
                                .secondary()
                                .size(ButtonSize::IconSm)
                                .icon("play")
                                .tooltip(t("Test sound"))
                                .disabled(busy || selected.is_empty())
                                .on_click(move |_, _, cx| preview_sound(sound, cx)),
                        )
                        .child(
                            Button::new(SharedString::from(format!("{select_id}-folder")))
                                .secondary()
                                .small()
                                .icon("folder-open")
                                .label(t("Folder"))
                                .disabled(busy)
                                .on_click(|_, _, cx| {
                                    if let Some(runtime) = Desktop::runtime(cx) {
                                        cx.open_with_system(&runtime.notification_sounds_folder());
                                    }
                                }),
                        ),
                ),
            )
            .footer(
                line(t("Volume")).child(
                    div()
                        .flex()
                        .w(px(192.))
                        .items_center()
                        .gap_3()
                        .child(
                            div().flex_1().min_w_0().child(
                                Slider::new(
                                    SharedString::from(format!("{select_id}-volume")),
                                    volume,
                                )
                                .range(0., 100.)
                                .disabled(disabled)
                                .on_change({
                                    let view = view.clone();
                                    move |value, _, cx| {
                                        view.update(cx, |this, cx| {
                                            this.volumes.insert(sound, value);
                                            cx.notify();
                                        })
                                        .ok();
                                    }
                                })
                                .on_commit(move |value, _, cx| {
                                    view.update(cx, |this, _| this.volumes.remove(&sound)).ok();
                                    save_sound(sound, SoundPatch::Volume(value.round() as u32), cx);
                                }),
                            ),
                        )
                        .child(percent(volume, p.foreground_muted)),
                ),
            )
    }

    /// The "Storage" subsection (`DesktopStorageSettings`).
    fn storage(
        &self,
        settings: &RecordingSettings,
        storage: &StorageInfo,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.palette().clone();
        let folder = if settings.output_folder.is_empty() {
            storage.output_folder.clone()
        } else {
            settings.output_folder.clone()
        };
        let total = storage.total_bytes;
        let other = storage.used_bytes.saturating_sub(storage.clips_bytes);
        let fraction = |value: u64| {
            if total > 0 {
                value as f32 / total as f32
            } else {
                0.
            }
        };
        let legend = |color: Hsla, label: SharedString, value: u64| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().size(px(10.)).rounded_full().bg(color))
                .child(div().text_color(p.foreground_dim).child(label))
                .child(div().medium().child(recording::bytes(value)))
        };
        subsection(
            t("Storage"),
            text(t(
                "Choose where clips are saved and review local disk usage.",
            )),
            None,
            cx,
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(div().fs_sm().medium().child(t("Capture folder")))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .flex_1()
                                        .min_w_0()
                                        .h(px(32.))
                                        .items_center()
                                        .px_3()
                                        .rounded(px(RADIUS_LG))
                                        .border_1()
                                        .border_color(p.border)
                                        .bg(p.input)
                                        .fs_sm()
                                        .text_color(p.foreground_dim)
                                        .child(div().truncate().child(folder)),
                                )
                                .child(
                                    Button::new("capture-folder")
                                        .secondary()
                                        .icon("folder-open")
                                        .label(t("Change"))
                                        .disabled(busy)
                                        .on_click(|_, _, cx| recording::choose_output_folder(cx)),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .justify_between()
                                .child(div().fs_sm().medium().child(t("Disk usage")))
                                .child(div().fs_xs().text_color(p.foreground_dim).child(tf(
                                    "{available} free of {total}",
                                    &[
                                        ("available", &recording::bytes(storage.available_bytes)),
                                        ("total", &recording::bytes(total)),
                                    ],
                                ))),
                        )
                        .child(
                            div()
                                .flex()
                                .w_full()
                                .h(px(10.))
                                .rounded_full()
                                .bg(p.surface_raised)
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(fraction(other)))
                                        .rounded_l_full()
                                        .bg(p.foreground_muted.opacity(0.6)),
                                )
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(fraction(storage.clips_bytes)))
                                        .when(other == 0, |this| this.rounded_l_full())
                                        .bg(p.accent),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_x_5()
                                .gap_y(px(6.))
                                .fs_xs()
                                .child(legend(p.foreground_muted.opacity(0.6), t("System"), other))
                                .child(legend(p.accent, t("Clips"), storage.clips_bytes))
                                .child(legend(
                                    p.surface_raised,
                                    t("Available"),
                                    storage.available_bytes,
                                )),
                        ),
                ),
        )
        .into_any_element()
    }
}

impl Render for DesktopCapturePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (Some(settings), Some(status), Some(storage)) = (
            recording::settings(cx),
            recording::status(cx),
            Recording::storage(cx),
        ) else {
            return match recording::load_error(cx) {
                Some(_) => recording::notice(&[], cx).unwrap_or_else(|| Empty.into_any_element()),
                None => loading(cx).into_any_element(),
            };
        };
        let busy = recording::busy(cx);
        sections()
            // The game picker shows its own "games" failures inline.
            .children(recording::notice(&[Scope::Sounds], cx))
            .child(self.mode(&settings, &status, busy, cx))
            .child(self.games(&settings, busy, cx))
            .children(self.hotkeys(&settings, busy, cx))
            .child(self.sounds(&settings, busy, cx))
            .child(self.storage(&settings, &storage, busy, cx))
            .into_any_element()
    }
}

/// A volume readout: "80%", right-aligned in 36px.
pub(super) fn percent(value: f32, color: Hsla) -> Div {
    div()
        .flex_none()
        .w(px(36.))
        .text_right()
        .fs_xs()
        .text_color(color)
        .child(format!("{}%", value.round() as u32))
}

fn status_label(settings: &RecordingSettings, status: &RecordingStatus) -> SharedString {
    if status.replay_active {
        return t("Replay buffer active");
    }
    if settings.capture_mode == RecordingCaptureMode::Display {
        return if settings.enabled {
            t("Display capture ready")
        } else {
            t("Display capture off")
        };
    }
    if !settings.enabled {
        return t("Capture is off");
    }
    match &status.active_game {
        Some(game) => tf("{game} is ready", &[("game", game)]),
        None => t("Waiting for a game"),
    }
}

/// `DesktopShortcutsState`, as far as this panel reads it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Shortcuts {
    supported: bool,
    binding: bool,
    configurable: bool,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RuleMode {
    Allow,
    Deny,
}

/// `RuleGroup`: one list of manual game rules.
fn rule_group(mode: RuleMode, games: &[RecordingAllowedGame], busy: bool, cx: &mut App) -> Div {
    let p = cx.palette().clone();
    let (title, description, add_label, empty, fallback) = match mode {
        RuleMode::Allow => (
            t("Always record"),
            t("Manual includes for games the automatic detector misses."),
            t("Add include"),
            t("No manual includes."),
            "gamepad-2",
        ),
        RuleMode::Deny => (
            t("Never record"),
            t("Manual excludes for launchers, tools, or apps that look game-like."),
            t("Add exclude"),
            t("No manual excludes."),
            "ban",
        ),
    };
    let id = if mode == RuleMode::Allow {
        "allow"
    } else {
        "deny"
    };
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .min_w_0()
                        .child(div().fs_sm().medium().child(title))
                        .child(
                            div()
                                .fs_xs()
                                .text_color(p.foreground_dim)
                                .child(description),
                        ),
                )
                .child(
                    Button::new(SharedString::from(format!("rule-add-{id}")))
                        .secondary()
                        .size(ButtonSize::Icon)
                        .icon("plus")
                        .tooltip(add_label)
                        .disabled(busy)
                        .on_click(move |_, window, cx| ProcessPicker::open(mode, window, cx)),
                ),
        )
        .map(|this| {
            if games.is_empty() {
                return this.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .fs_xs()
                        .text_color(p.foreground_dim)
                        .child(icon_tile(
                            32.,
                            icon_sized(fallback, 16., p.foreground_dim),
                            cx,
                        ))
                        .child(empty),
                );
            }
            this.child(list(
                games.iter().map(|game| {
                    let game_id = game.id.clone();
                    let detail = game
                        .path
                        .clone()
                        .or_else(|| game.executable.clone())
                        .or_else(|| game.window_class.clone())
                        .unwrap_or_default();
                    list_item()
                        .child(game_row(&game.name, detail, None, fallback, cx))
                        .child(
                            Button::new(SharedString::from(format!(
                                "rule-remove-{id}-{}",
                                game.id
                            )))
                            .ghost()
                            .size(ButtonSize::IconSm)
                            .icon("trash")
                            .tooltip(tf("Remove {name}", &[("name", &game.name)]))
                            .disabled(busy)
                            .on_click(move |_, _, cx| {
                                let game_id = game_id.clone();
                                recording::update(cx, move |next| match mode {
                                    RuleMode::Allow => {
                                        next.allowed_games.retain(|game| game.id != game_id)
                                    }
                                    RuleMode::Deny => {
                                        next.denied_games.retain(|game| game.id != game_id)
                                    }
                                });
                            }),
                        )
                        .into_any_element()
                }),
                cx,
            ))
        })
}

/// A game or process: its icon tile, name, and up to two detail lines.
fn game_row(name: &str, detail: String, path: Option<String>, fallback: &str, cx: &App) -> Div {
    let p = cx.palette();
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap_3()
        // Icons arrive as data URLs, which the image cache doesn't load.
        .child(icon_tile(
            32.,
            icon_sized(fallback, 16., p.foreground_muted),
            cx,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().fs_sm().medium().child(name.to_owned()))
                .child(
                    div()
                        .mt(px(2.))
                        .truncate()
                        .fs_xs()
                        .text_color(p.foreground_dim)
                        .child(detail),
                )
                .when_some(path, |this, path| {
                    this.child(
                        div()
                            .mt(px(2.))
                            .truncate()
                            .fs_xs()
                            .text_color(p.foreground_faint)
                            .child(path),
                    )
                }),
        )
}

/// `allowedGameKey`: rules match by path, executable and window class.
fn game_key(game: &RecordingAllowedGame) -> String {
    [&game.path, &game.executable, &game.window_class]
        .map(|value| value.as_deref().unwrap_or_default().trim().to_lowercase())
        .join(":")
}

/// Adds `game` to one list and drops it from the other.
fn add_game(game: RecordingAllowedGame, mode: RuleMode, cx: &mut App) {
    recording::update(cx, |next| {
        let key = game_key(&game);
        let rules = &mut next.recorder;
        let (add, remove) = match mode {
            RuleMode::Allow => (&mut rules.allowed_games, &mut rules.denied_games),
            RuleMode::Deny => (&mut rules.denied_games, &mut rules.allowed_games),
        };
        remove.retain(|other| game_key(other) != key);
        if !add.iter().any(|other| game_key(other) == key) {
            add.push(game);
        }
    });
}

/// The process picker dialog of `AllowedGamesSection`.
struct ProcessPicker {
    mode: RuleMode,
    query: Entity<InputState>,
    processes: Vec<RecordingGameProcess>,
    loading: bool,
    generation: u64,
    _subscription: Subscription,
}

impl ProcessPicker {
    fn open(mode: RuleMode, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let query = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search processes")));
            let subscription = cx.subscribe(&query, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            });
            let mut picker = Self {
                mode,
                query,
                processes: Vec::new(),
                loading: false,
                generation: 0,
                _subscription: subscription,
            };
            picker.reload(cx);
            picker
        });
        dialog::open(view, window, cx);
    }

    /// `listGameProcesses`: running processes that can become a rule.
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.generation += 1;
        let generation = self.generation;
        Recording::set_error(Scope::Games, None, cx);
        let request = Desktop::invoke("recording.listGameProcesses", vec![], cx);
        cx.spawn(async move |this, cx| {
            let result = request
                .await
                .and_then(|value| Ok(serde_json::from_value::<Vec<RecordingGameProcess>>(value)?));
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.loading = false;
                match result {
                    Ok(processes) => this.processes = processes,
                    Err(error) => {
                        this.processes.clear();
                        let text = recording::message(
                            &error.to_string(),
                            "Couldn't load running processes.",
                        );
                        Recording::set_error(Scope::Games, Some(text), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl ModalView for ProcessPicker {}

impl Render for ProcessPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let id = cx.entity_id();
        let mode = self.mode;
        let busy = recording::busy(cx);
        let error = Recording::error(Scope::Games, cx);
        let settings = recording::settings(cx);
        let selected: Vec<String> = settings
            .as_ref()
            .map(|settings| match mode {
                RuleMode::Allow => &settings.allowed_games,
                RuleMode::Deny => &settings.denied_games,
            })
            .into_iter()
            .flatten()
            .map(game_key)
            .collect();
        let query = self.query.read(cx).value().trim().to_lowercase();
        let filtered: Vec<&RecordingGameProcess> = self
            .processes
            .iter()
            .filter(|process| query.is_empty() || process_matches(process, &query))
            .collect();
        let centered = |child: AnyElement| {
            div()
                .flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap_2()
                .px_4()
                .text_center()
                .fs_sm()
                .child(child)
        };
        let content = if self.loading && self.processes.is_empty() {
            centered(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_color(p.foreground_muted)
                    .child(spinner(16., p.foreground_muted))
                    .child(t("Loading processes"))
                    .into_any_element(),
            )
            .into_any_element()
        } else if !filtered.is_empty() {
            list(
                filtered.into_iter().enumerate().map(|(index, process)| {
                    let game = game_from_process(process);
                    let added = selected.contains(&game_key(&game));
                    let detail = process
                        .window_title
                        .clone()
                        .or_else(|| process.executable.clone())
                        .unwrap_or_else(|| format!("PID {}", process.process_id));
                    list_item()
                        .child(game_row(
                            &process.name,
                            detail,
                            process.path.clone(),
                            "app-window",
                            cx,
                        ))
                        .child(
                            Button::new(("process-add", index))
                                .variant(if added {
                                    ButtonVariant::Secondary
                                } else {
                                    ButtonVariant::Primary
                                })
                                .small()
                                .disabled(busy || added)
                                .icon(match (added, mode) {
                                    (true, _) => "check",
                                    (false, RuleMode::Deny) => "ban",
                                    (false, RuleMode::Allow) => "plus",
                                })
                                .label(match (added, mode) {
                                    (true, _) => t("Added"),
                                    (false, RuleMode::Deny) => t("Block"),
                                    (false, RuleMode::Allow) => t("Add"),
                                })
                                .on_click(move |_, _, cx| add_game(game.clone(), mode, cx)),
                        )
                        .into_any_element()
                }),
                cx,
            )
            .into_any_element()
        } else if error.is_some() && self.processes.is_empty() {
            Empty.into_any_element()
        } else {
            centered(
                div()
                    .text_color(p.foreground_dim)
                    .child(t("No matching processes found."))
                    .into_any_element(),
            )
            .into_any_element()
        };
        // DialogContent: h-[min(80vh,34rem)] max-w-[640px].
        dialog::panel(640., cx)
            .h(px(544.))
            .child(dialog::header_with_close(
                match mode {
                    RuleMode::Allow => t("Add manual include"),
                    RuleMode::Deny => t("Add manual exclude"),
                },
                None,
                move |window, cx| dialog::close(id, window, cx),
                cx,
            ))
            .child(
                dialog::body()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(
                                TextField::new(&self.query).prefix(icon_sized(
                                    "search",
                                    16.,
                                    p.foreground_dim,
                                )),
                            ))
                            .child(
                                Button::new("process-refresh")
                                    .secondary()
                                    .size(ButtonSize::Icon)
                                    .icon("refresh-cw")
                                    .icon_size(16.)
                                    .tooltip(t("Refresh"))
                                    .loading(self.loading)
                                    .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
                            ),
                    )
                    .when_some(error, |this, error| {
                        this.child(callout(Tone::Danger, Some("circle-alert"), error, cx))
                    })
                    .child(
                        div()
                            .id("process-list")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .smooth_scroll(None)
                            .child(content),
                    ),
            )
    }
}

/// `allowedGameFromProcess`.
fn game_from_process(process: &RecordingGameProcess) -> RecordingAllowedGame {
    RecordingAllowedGame {
        id: match &process.path {
            Some(path) => format!("path:{}", path.to_lowercase()),
            None => format!("process:{}", process.process_id),
        },
        name: process.name.clone(),
        executable: process.executable.clone(),
        path: process.path.clone(),
        window_class: None,
        icon_url: process.icon_url.clone(),
    }
}

fn process_matches(process: &RecordingGameProcess, query: &str) -> bool {
    [
        Some(process.name.clone()),
        process.executable.clone(),
        process.path.clone(),
        process.window_title.clone(),
        Some(process.process_id.to_string()),
    ]
    .into_iter()
    .flatten()
    .any(|value| value.to_lowercase().contains(query))
}

/// `RecordingNotificationSoundOption`.
#[derive(Clone, Deserialize)]
struct SoundOption {
    name: String,
    path: String,
}

/// `RecordingNotificationSoundEvent`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Sound {
    ReplayBufferStarted,
    ClipSaved,
}

enum SoundPatch {
    Enabled(bool),
    Volume(u32),
    Path(String),
}

impl Sound {
    fn id(self) -> &'static str {
        match self {
            Sound::ReplayBufferStarted => "replayBufferStarted",
            Sound::ClipSaved => "clipSaved",
        }
    }

    fn select_id(self) -> &'static str {
        match self {
            Sound::ReplayBufferStarted => "sound-replay-buffer-started",
            Sound::ClipSaved => "sound-clip-saved",
        }
    }

    fn title(self) -> SharedString {
        match self {
            Sound::ReplayBufferStarted => t("Replay buffer started"),
            Sound::ClipSaved => t("Save clip"),
        }
    }

    fn description(self) -> SharedString {
        match self {
            Sound::ReplayBufferStarted => t("Played when Alloy starts keeping replay clips ready."),
            Sound::ClipSaved => t("Played when the replay hotkey starts saving a clip."),
        }
    }

    fn default_file(self) -> &'static str {
        match self {
            Sound::ReplayBufferStarted => "start_recording.wav",
            Sound::ClipSaved => "clip_saved.wav",
        }
    }

    /// Whether it plays, its volume, and its file.
    fn settings(self, settings: &RecordingSettings) -> (bool, u32, String) {
        let sounds = &settings.notification_sounds;
        let sound = match self {
            Sound::ReplayBufferStarted => &sounds.replay_buffer_started,
            Sound::ClipSaved => &sounds.clip_saved,
        };
        (sound.enabled, sound.volume, sound.path.clone())
    }
}

fn save_sound(sound: Sound, patch: SoundPatch, cx: &mut App) {
    recording::update(cx, |next| {
        let sounds = &mut next.notification_sounds;
        let target = match sound {
            Sound::ReplayBufferStarted => &mut sounds.replay_buffer_started,
            Sound::ClipSaved => &mut sounds.clip_saved,
        };
        match patch {
            SoundPatch::Enabled(enabled) => target.enabled = enabled,
            SoundPatch::Volume(volume) => target.volume = volume,
            SoundPatch::Path(path) => target.path = path,
        }
    });
}

/// `previewNotificationSound`: plays the event's sound once.
fn preview_sound(sound: Sound, cx: &mut App) {
    let request = Desktop::invoke(
        "recording.previewNotificationSound",
        vec![sound.id().into()],
        cx,
    );
    cx.spawn(async move |cx| {
        if let Err(error) = request.await {
            cx.update(|cx| {
                toast::error(
                    recording::message(&error.to_string(), "Couldn't play the sound."),
                    cx,
                )
            });
        }
    })
    .detach();
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(path)
}
