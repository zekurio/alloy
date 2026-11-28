//! The shared save bar's state (`settings-save-context.tsx`): every form in
//! the open settings panel registers here with its dirty/saving/valid state
//! and its save and discard actions. The dialog's save bar saves or discards
//! them all, and closing or switching sections with unsaved edits is blocked
//! (the bar flashes for attention instead).

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::*;

use crate::i18n::t;
use crate::ui::toast;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FormSnapshot {
    /// The form differs from the saved values.
    pub dirty: bool,
    /// A save is in flight.
    pub saving: bool,
    /// An invalid form keeps the shared save action disabled.
    pub valid: bool,
}

pub type SaveAction = Rc<dyn Fn(&mut Window, &mut App) -> Task<Result<(), String>>>;
pub type DiscardAction = Rc<dyn Fn(&mut Window, &mut App)>;

struct Form {
    snapshot: FormSnapshot,
    save: SaveAction,
    discard: DiscardAction,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Feedback {
    #[default]
    Idle,
    Pending,
    Success,
    Error,
}

#[derive(Default)]
pub struct SettingsSave {
    forms: BTreeMap<String, Form>,
    /// Bumped each time a close or section switch is blocked, so the bar can
    /// replay its attention flash.
    pub attention: u64,
    pub feedback: Feedback,
    /// Bumped per save and per discard, so an older save's outcome never
    /// replaces a newer state.
    generation: u64,
}

impl Global for SettingsSave {}

impl SettingsSave {
    /// Adds or updates a form. Call it whenever the form's state changes.
    pub fn register(
        id: impl Into<String>,
        snapshot: FormSnapshot,
        save: SaveAction,
        discard: DiscardAction,
        cx: &mut App,
    ) {
        let store = cx.default_global::<SettingsSave>();
        store.forms.insert(
            id.into(),
            Form {
                snapshot,
                save,
                discard,
            },
        );
        cx.refresh_windows();
    }

    pub fn unregister(id: &str, cx: &mut App) {
        if cx.has_global::<SettingsSave>() {
            cx.global_mut::<SettingsSave>().forms.remove(id);
            cx.refresh_windows();
        }
    }

    pub fn clear(cx: &mut App) {
        cx.set_global(SettingsSave::default());
    }

    fn read(cx: &App) -> Option<&SettingsSave> {
        cx.try_global::<SettingsSave>()
    }

    pub fn dirty(cx: &App) -> bool {
        Self::read(cx).is_some_and(|store| store.forms.values().any(|form| form.snapshot.dirty))
    }

    pub fn saving(cx: &App) -> bool {
        Self::read(cx).is_some_and(|store| store.forms.values().any(|form| form.snapshot.saving))
    }

    pub fn valid(cx: &App) -> bool {
        Self::read(cx).is_none_or(|store| {
            store
                .forms
                .values()
                .filter(|form| form.snapshot.dirty)
                .all(|form| form.snapshot.valid)
        })
    }

    pub fn feedback(cx: &App) -> Feedback {
        Self::read(cx)
            .map(|store| store.feedback.clone())
            .unwrap_or_default()
    }

    pub fn attention(cx: &App) -> u64 {
        Self::read(cx).map_or(0, |store| store.attention)
    }

    /// Flashes the save bar: a close or switch was blocked.
    pub fn request_attention(cx: &mut App) {
        cx.default_global::<SettingsSave>().attention += 1;
        cx.refresh_windows();
    }

    /// Saves every dirty form; failures land in the feedback. Does nothing
    /// while a save runs or while a dirty form is invalid.
    pub fn save_all(window: &mut Window, cx: &mut App) {
        if Self::saving(cx) || !Self::valid(cx) || Self::feedback(cx) == Feedback::Pending {
            return;
        }
        let actions: Vec<SaveAction> = Self::read(cx)
            .map(|store| {
                store
                    .forms
                    .values()
                    .filter(|form| form.snapshot.dirty && !form.snapshot.saving)
                    .map(|form| form.save.clone())
                    .collect()
            })
            .unwrap_or_default();
        if actions.is_empty() {
            return;
        }
        let store = cx.default_global::<SettingsSave>();
        store.feedback = Feedback::Pending;
        store.generation += 1;
        let generation = store.generation;
        let tasks: Vec<_> = actions.iter().map(|save| save(window, cx)).collect();
        cx.spawn(async move |cx| {
            let mut error = None;
            for task in tasks {
                if let Err(message) = task.await {
                    error.get_or_insert(message);
                }
            }
            let succeeded = error.is_none();
            cx.update(|cx| {
                let store = cx.default_global::<SettingsSave>();
                if store.generation != generation {
                    return;
                }
                store.feedback = if succeeded {
                    Feedback::Success
                } else {
                    Feedback::Error
                };
                // The banner already says the generic failure; a failure's
                // own message shows as a toast.
                if let Some(message) = error
                    && message != t("Couldn't save changes").as_ref()
                {
                    toast::error(message, cx);
                }
                cx.refresh_windows();
            });
            if succeeded {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1400))
                    .await;
                cx.update(|cx| {
                    let store = cx.default_global::<SettingsSave>();
                    if store.generation == generation && store.feedback == Feedback::Success {
                        store.feedback = Feedback::Idle;
                        cx.refresh_windows();
                    }
                });
            }
        })
        .detach();
        cx.refresh_windows();
    }

    pub fn discard_all(window: &mut Window, cx: &mut App) {
        let actions: Vec<DiscardAction> = Self::read(cx)
            .map(|store| {
                store
                    .forms
                    .values()
                    .filter(|form| form.snapshot.dirty)
                    .map(|form| form.discard.clone())
                    .collect()
            })
            .unwrap_or_default();
        let store = cx.default_global::<SettingsSave>();
        store.feedback = Feedback::Idle;
        store.generation += 1;
        for discard in actions {
            discard(window, cx);
        }
        cx.refresh_windows();
    }
}
