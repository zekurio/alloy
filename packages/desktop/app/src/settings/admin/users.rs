//! Settings › Administration › Users (`AdminUsersPanel`): the searchable
//! user cards (`AdminUsersCard`, `UsersList`, `useAdminUsers`), the edit,
//! ban and delete dialogs (`admin-user-dialogs.tsx`), and passkey links and
//! invites (`admin-passkey-link.tsx`).

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Map, Value};

use super::{SEARCH_WIDTH, error_text};
use crate::api::admin::{AdminUser, PasskeyLink, UserRole, UserStatus};
use crate::app::AppState;
use crate::format;
use crate::i18n::{t, tf, tp};
use crate::runtime;
use crate::settings::panel::{
    Feedback, HasPopups, Popups, card, list_empty, loading, measure, select,
};
use crate::theme::ActivePalette;
use crate::ui::controls::{Tone, badge, callout, field, field_error};
use crate::ui::dialog::{self, ConfirmDialog, ModalView};
use crate::ui::menu::{Menu, MenuEntry};
use crate::ui::text_field::TextField;
use crate::ui::toast;
use crate::ui::{Button, ButtonSize, RADIUS_MD, TextScale, avatar_colors, icon_sized, spinner};

const GIB: f64 = 1024. * 1024. * 1024.;
/// `Number.MAX_SAFE_INTEGER`.
const MAX_SAFE: f64 = 9_007_199_254_740_991.;

pub struct AdminUsersPanel {
    search: Entity<InputState>,
    users: Option<Vec<AdminUser>>,
    load_error: Option<String>,
    total: u64,
    next_cursor: Option<String>,
    fetching_more: bool,
    /// Search must not unmount the controls after the first load.
    settled: bool,
    generation: u64,
    /// The user a mutation is working on; their menu stays disabled.
    busy: Option<String>,
    menus: Popups,
    width: f32,
    _subscription: Subscription,
}

impl HasPopups for AdminUsersPanel {
    fn popups(&mut self) -> &mut Popups {
        &mut self.menus
    }
}

impl AdminUsersPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search users")));
        let subscription = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.load(false, cx);
            }
        });
        let mut this = Self {
            search,
            users: None,
            load_error: None,
            total: 0,
            next_cursor: None,
            fetching_more: false,
            settled: false,
            generation: 0,
            busy: None,
            menus: Popups::default(),
            width: 0.,
            _subscription: subscription,
        };
        this.load(false, cx);
        this
    }

    fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_owned()
    }

    /// Loads the first page for the current search, or the next one.
    fn load(&mut self, more: bool, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        let search = Some(self.query(cx)).filter(|search| !search.is_empty());
        let cursor = if more {
            let Some(cursor) = self.next_cursor.clone() else {
                return;
            };
            self.fetching_more = true;
            Some(cursor)
        } else {
            self.generation += 1;
            self.users = None;
            self.load_error = None;
            None
        };
        let generation = self.generation;
        cx.notify();
        let task = runtime::io(async move { api.admin_users(cursor, search).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.fetching_more = false;
                this.settled = true;
                match result {
                    Ok(page) => {
                        this.total = page.total;
                        this.next_cursor = page.next_cursor;
                        this.users.get_or_insert_default().extend(page.users);
                    }
                    // Loaded rows win over an error, so a failed "Load more"
                    // keeps the list.
                    Err(error) if this.users.is_none() => {
                        this.load_error = Some(error_text(&error, "Failed to load users"))
                    }
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn replace(&mut self, user: AdminUser, cx: &mut Context<Self>) {
        if let Some(row) = self
            .users
            .iter_mut()
            .flatten()
            .find(|row| row.id == user.id)
        {
            *row = user;
        }
        cx.notify();
    }

    /// Runs `request` against one user, keeping their menu disabled
    /// meanwhile; the updated row replaces theirs.
    fn mutate(
        &mut self,
        id: String,
        body: Value,
        fallback: &'static str,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let Some(api) = AppState::api(cx) else {
            return Task::ready(Err(t(fallback).to_string()));
        };
        self.busy = Some(id.clone());
        cx.notify();
        let task = runtime::io(async move { api.admin_update_user(&id, &body).await });
        cx.spawn(async move |this, cx| {
            let result = task.await.map_err(|error| error_text(&error, fallback));
            this.update(cx, |this, cx| {
                this.busy = None;
                if let Ok(user) = &result {
                    this.replace(user.clone(), cx);
                }
                cx.notify();
            })
            .ok();
            result.map(|_| ())
        })
    }

    fn toggle_status(&mut self, user: &AdminUser, window: &mut Window, cx: &mut Context<Self>) {
        let banned = user.admin_suspended_at.is_some();
        let view = cx.weak_entity();
        let id = user.id.clone();
        ConfirmDialog::open(
            if banned {
                tf("Unban {username}?", &[("username", &user.username)])
            } else {
                tf("Ban {username}?", &[("username", &user.username)])
            },
            if banned {
                t("They'll be able to sign in and their clips will be visible again.")
            } else {
                t(
                    "They won't be able to sign in and their clips will be hidden. Their data is kept and you can unban them later.",
                )
            },
            if banned { t("Unban") } else { t("Ban") },
            !banned,
            move |_, cx| {
                let status = if banned {
                    UserStatus::Active
                } else {
                    UserStatus::Disabled
                };
                let body = serde_json::json!({ "status": status });
                let id = id.clone();
                view.update(cx, |this, cx| {
                    this.mutate(id, body, "Couldn't update user", cx)
                })
                .unwrap_or_else(|_| Task::ready(Ok(())))
            },
            window,
            cx,
        );
    }

    fn delete(&mut self, user: &AdminUser, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        let id = user.id.clone();
        ConfirmDialog::open(
            tf("Delete {username}?", &[("username", &user.username)]),
            t("This removes their sessions and clips. It can't be undone."),
            t("Delete"),
            true,
            move |_, cx| {
                let Some(api) = AppState::api(cx) else {
                    return Task::ready(Err(t("Couldn't remove user").to_string()));
                };
                let id = id.clone();
                let view = view.clone();
                view.update(cx, |this, cx| {
                    this.busy = Some(id.clone());
                    cx.notify();
                })
                .ok();
                let task = runtime::io({
                    let id = id.clone();
                    async move { api.delete_user(&id).await }
                });
                cx.spawn(async move |cx| {
                    let result = task
                        .await
                        .map_err(|error| error_text(&error, "Couldn't remove user"));
                    view.update(cx, |this, cx| {
                        this.busy = None;
                        if result.is_ok() {
                            if let Some(users) = &mut this.users {
                                users.retain(|user| user.id != id);
                            }
                            this.total = this.total.saturating_sub(1);
                        }
                        cx.notify();
                    })
                    .ok();
                    result
                })
            },
            window,
            cx,
        );
    }

    /// `UserCard`.
    fn user_card(
        &self,
        index: usize,
        user: &AdminUser,
        passkeys: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.palette().clone();
        let current = AppState::user(cx).map(|user| user.id);
        let is_self = current.as_deref() == Some(user.id.as_str());
        let banned = user.admin_suspended_at.is_some();
        let busy = self.busy.as_deref() == Some(user.id.as_str());
        let tone = usage_tone(user.storage_used_bytes, user.storage_quota_bytes);
        let tone_color = match tone {
            Tone::Danger => Some(p.danger),
            Tone::Warning => Some(p.warning),
            _ => None,
        };
        let (bg, fg) = avatar_colors(&user.id);
        let image = super::asset(user.image.as_deref(), cx);
        let menu_id = SharedString::from(format!("user-menu-{}", user.id));
        let open = self.menus.is_open(&menu_id);
        let view = cx.weak_entity();
        let entries = {
            let mut entries = Vec::new();
            let edit_user = user.clone();
            let edit_view = view.clone();
            entries.push(
                MenuEntry::item("edit", t("Edit user"), move |window, cx| {
                    EditUserDialog::open(edit_user.clone(), edit_view.clone(), window, cx)
                })
                .icon("pencil"),
            );
            if passkeys {
                let link_user = user.clone();
                entries.push(
                    MenuEntry::item(
                        "passkey-link",
                        t("Create passkey link"),
                        move |window, cx| {
                            PasskeyLinkDialog::open(Some(link_user.clone()), window, cx)
                        },
                    )
                    .icon("key-round"),
                );
            }
            let status_user = user.clone();
            let status_view = view.clone();
            // Locking yourself out of the instance is never the intent.
            entries.push(
                MenuEntry::item(
                    "status",
                    if banned {
                        t("Unban user")
                    } else {
                        t("Ban user")
                    },
                    move |window, cx| {
                        status_view
                            .update(cx, |this, cx| this.toggle_status(&status_user, window, cx))
                            .ok();
                    },
                )
                .icon(if banned { "user-check" } else { "user-x" })
                .disabled(is_self),
            );
            let delete_user = user.clone();
            let delete_view = view.clone();
            entries.push(
                MenuEntry::item("delete", t("Delete user"), move |window, cx| {
                    delete_view
                        .update(cx, |this, cx| this.delete(&delete_user, window, cx))
                        .ok();
                })
                .icon("trash")
                .destructive()
                .disabled(is_self),
            );
            entries
        };
        let toggle_id = menu_id.clone();
        let dismiss_id = menu_id.clone();
        let dismiss_view = view.clone();
        card(cx)
            .flex_row()
            .items_center()
            .gap_4()
            .p_4()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size_16()
                    .rounded(px(RADIUS_MD))
                    .overflow_hidden()
                    .bg(p.surface_sunken)
                    .map(|this| match image {
                        Some(image) => this.child(
                            img(image)
                                .size_full()
                                .rounded(px(RADIUS_MD))
                                .object_fit(ObjectFit::Cover),
                        ),
                        None => this.bg(bg).child(icon_sized("user", 32., fg)),
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .truncate()
                                    .fs_base()
                                    .semibold()
                                    .child(user.username.clone()),
                            )
                            .when(user.status == UserStatus::Disabled, |this| {
                                this.child(badge(
                                    if banned { t("Banned") } else { t("Disabled") },
                                    Tone::Danger,
                                    cx,
                                ))
                            }),
                    )
                    .child(
                        div()
                            .truncate()
                            .fs_sm()
                            .text_color(p.foreground_muted)
                            .child(user.username.clone()),
                    )
                    .child(
                        div()
                            .mt_1()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .fs_xs()
                            .text_color(p.foreground_faint)
                            .child(div().flex_none().child(format!(
                                "{} {}",
                                user.clip_count,
                                tp(user.clip_count, "clip", "clips", &[])
                            )))
                            .child(
                                div()
                                    .truncate()
                                    .when_some(tone_color, |this, color| this.text_color(color))
                                    .child(usage(
                                        user.storage_used_bytes,
                                        user.storage_quota_bytes,
                                    )),
                            ),
                    )
                    .when_some(user.storage_quota_bytes, |this, quota| {
                        let percent = (user.storage_used_bytes as f64 / quota.max(1) as f64 * 100.)
                            .round()
                            .min(100.) as f32;
                        this.child(
                            div()
                                .mt(px(6.))
                                .relative()
                                .h(px(3.))
                                .w_full()
                                .rounded_full()
                                .overflow_hidden()
                                .bg(p.border)
                                .child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .top_0()
                                        .bottom_0()
                                        .w(relative(percent / 100.))
                                        .bg(tone_color.unwrap_or(p.accent)),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        Button::new(("user-actions", index))
                            .ghost()
                            .size(ButtonSize::IconSm)
                            .icon("ellipsis-vertical")
                            .icon_size(14.)
                            .tooltip(t("User actions"))
                            .disabled(busy)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.menus.toggle(&toggle_id);
                                cx.notify();
                            })),
                    )
                    .when(open, |this| {
                        this.child(
                            Menu::new(menu_id.clone(), move |_, cx| {
                                dismiss_view
                                    .update(cx, |this, cx| {
                                        this.menus.dismiss(&dismiss_id);
                                        cx.notify();
                                    })
                                    .ok();
                            })
                            .offset(6.)
                            .entries(entries),
                        )
                    }),
            )
            .into_any_element()
    }
}

impl Render for AdminUsersPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.settled {
            return loading(cx).into_any_element();
        }
        let p = cx.palette().clone();
        let passkeys = AppState::get(cx)
            .connection
            .as_ref()
            .is_some_and(|connection| connection.auth.passkey_enabled);
        let query = self.query(cx);
        let list = if let Some(error) = &self.load_error {
            callout(Tone::Danger, None, div().fs_xs().child(error.clone()), cx).into_any_element()
        } else if let Some(users) = self.users.clone() {
            if users.is_empty() {
                list_empty(
                    if query.is_empty() {
                        t("No users yet")
                    } else {
                        t("No users found")
                    },
                    cx,
                )
                .into_any_element()
            } else {
                let gap = 12.;
                let columns = (((self.width + gap) / (360. + gap)).floor() as usize).max(1);
                let cards: Vec<AnyElement> = users
                    .iter()
                    .enumerate()
                    .map(|(index, user)| self.user_card(index, user, passkeys, cx))
                    .collect();
                let mut cards = cards.into_iter();
                let rows = users.len().div_ceil(columns);
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(measure(cx.weak_entity(), |this: &mut Self, width| {
                                let changed = (this.width - width).abs() > 0.5;
                                this.width = width;
                                changed
                            }))
                            .children((0..rows).map(|_| {
                                let row: Vec<AnyElement> = cards.by_ref().take(columns).collect();
                                let filler = columns - row.len();
                                div()
                                    .flex()
                                    .gap_3()
                                    .children(
                                        row.into_iter()
                                            .map(|card| div().flex_1().min_w_0().child(card)),
                                    )
                                    .children((0..filler).map(|_| div().flex_1()))
                            })),
                    )
                    .when(self.next_cursor.is_some(), |this| {
                        this.child(
                            div().flex().justify_center().child(
                                Button::new("users-more")
                                    .ghost()
                                    .small()
                                    .label(if self.fetching_more {
                                        t("Loading…")
                                    } else {
                                        t("Load more")
                                    })
                                    .disabled(self.fetching_more)
                                    .on_click(cx.listener(|this, _, _, cx| this.load(true, cx))),
                            ),
                        )
                    })
                    .into_any_element()
            }
        } else {
            div()
                .flex()
                .justify_center()
                .py_3()
                .child(spinner(16., p.foreground_muted))
                .into_any_element()
        };
        let search = self.search.clone();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(div().fs_sm().text_color(p.foreground_muted).child(format!(
                        "{} {}",
                        self.total,
                        tp(self.total, "user", "users", &[])
                    )))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div().w(px(SEARCH_WIDTH)).child(
                                    TextField::new(&self.search)
                                        .prefix(icon_sized("search", 16., p.foreground_muted))
                                        .when(!query.is_empty(), |field| {
                                            field.suffix(
                                                div().mr(px(-8.)).child(
                                                    Button::new("users-clear-search")
                                                        .ghost()
                                                        .size(ButtonSize::IconXs)
                                                        .icon("x")
                                                        .tooltip(t("Clear search"))
                                                        .on_click(move |_, window, cx| {
                                                            search.update(cx, |input, cx| {
                                                                input.set_value("", window, cx)
                                                            })
                                                        }),
                                                ),
                                            )
                                        }),
                                ),
                            )
                            // An invite makes a passkey account. With passkeys
                            // off, people join by signing in with the provider.
                            .when(passkeys, |this| {
                                this.child(
                                    Button::new("users-invite")
                                        .secondary()
                                        .size(ButtonSize::Icon)
                                        .icon("user-plus")
                                        .tooltip(t("Invite someone"))
                                        .on_click(|_, window, cx| {
                                            PasskeyLinkDialog::open(None, window, cx)
                                        }),
                                )
                            }),
                    ),
            )
            .child(list)
            .into_any_element()
    }
}

/// `EditUserDialog`: role and storage quota. A saved change closes it.
struct EditUserDialog {
    user: AdminUser,
    panel: WeakEntity<AdminUsersPanel>,
    role: UserRole,
    quota: Entity<InputState>,
    popups: Popups,
    pending: bool,
    error: Option<String>,
    _subscription: Subscription,
}

impl HasPopups for EditUserDialog {
    fn popups(&mut self) -> &mut Popups {
        &mut self.popups
    }
}

impl ModalView for EditUserDialog {
    fn request_dismiss(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.pending
    }
}

impl EditUserDialog {
    fn open(
        user: AdminUser,
        panel: WeakEntity<AdminUsersPanel>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| {
            let quota = cx.new(|cx| {
                let mut input = InputState::new(window, cx).placeholder(t("Unlimited"));
                input.set_value(quota_text(user.storage_quota_bytes), window, cx);
                input
            });
            let subscription = cx.subscribe_in(
                &quota,
                window,
                |this: &mut Self, _, event, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            );
            Self {
                role: user.role,
                user,
                panel,
                quota,
                popups: Popups::default(),
                pending: false,
                error: None,
                _subscription: subscription,
            }
        });
        dialog::open(view, window, cx);
    }

    /// `adminUserFieldChanges`: the edited fields that differ from the
    /// stored user, or why the quota is invalid.
    fn changes(&self, cx: &App) -> Result<Map<String, Value>, String> {
        let quota = parse_quota(&self.quota.read(cx).value())?;
        let mut changes = Map::new();
        if self.role != self.user.role {
            changes.insert(
                "role".into(),
                serde_json::to_value(self.role).unwrap_or_default(),
            );
        }
        if quota != self.user.storage_quota_bytes {
            changes.insert("storageQuotaBytes".into(), quota.into());
        }
        Ok(changes)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending || number_invalid(&self.quota.read(cx).value()) {
            return;
        }
        let changes = match self.changes(cx) {
            Ok(changes) => changes,
            Err(error) => {
                self.error = Some(error);
                cx.notify();
                return;
            }
        };
        let id = cx.entity_id();
        if changes.is_empty() {
            dialog::close(id, window, cx);
            return;
        }
        let is_self = AppState::user(cx).is_some_and(|user| user.id == self.user.id);
        if is_self && self.role == UserRole::User && changes.contains_key("role") {
            self.error = None;
            cx.notify();
            toast::error(
                t("Demote yourself from the profile page after promoting another admin first."),
                cx,
            );
            return;
        }
        let Some(task) = self
            .panel
            .update(cx, |panel, cx| {
                panel.mutate(
                    self.user.id.clone(),
                    Value::Object(changes),
                    "Couldn't update user",
                    cx,
                )
            })
            .ok()
        else {
            return;
        };
        self.pending = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.pending = false;
                match result {
                    Ok(()) => dialog::close(id, window, cx),
                    Err(error) => toast::error(error, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for EditUserDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = cx.entity_id();
        // An invalid quota keeps Save enabled so submitting can say what's
        // wrong, except where the number input itself is invalid.
        let dirty = self.changes(cx).map_or(true, |changes| !changes.is_empty());
        let number_invalid = number_invalid(&self.quota.read(cx).value());
        let view = cx.weak_entity();
        dialog::panel_secondary(440., cx)
            .child(
                dialog::header(
                    t("Edit user"),
                    Some(tf(
                        "Update role and storage quota for {username}.",
                        &[("username", &self.user.username)],
                    )),
                    cx,
                )
                .pt_4(),
            )
            .child(
                dialog::body()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(field(
                        t("Role"),
                        false,
                        select("user-role", Some(self.role), &self.popups, cx)
                            .options([
                                crate::ui::controls::SelectOption::new(UserRole::User, t("User")),
                                crate::ui::controls::SelectOption::new(UserRole::Admin, t("Admin")),
                            ])
                            .width(relative(1.))
                            .disabled(self.pending)
                            .on_select(move |role, _, cx| {
                                view.update(cx, |this, cx| {
                                    this.role = role;
                                    cx.notify();
                                })
                                .ok();
                            }),
                        None,
                        None,
                        cx,
                    ))
                    .when_some(self.error.clone(), |this, error| {
                        this.child(field_error(error, cx))
                    })
                    .child(field(
                        t("Storage quota (GiB)"),
                        false,
                        TextField::new(&self.quota).disabled(self.pending),
                        None,
                        None,
                        cx,
                    )),
            )
            .child(
                dialog::footer()
                    .pb_4()
                    .child(
                        Button::new("user-cancel")
                            .ghost()
                            .label(t("Cancel"))
                            .disabled(self.pending)
                            .on_click(move |_, window, cx| dialog::close(id, window, cx)),
                    )
                    .child(
                        Button::new("user-save")
                            .map(|button| {
                                if self.pending {
                                    button.loading(true).label(t("Saving…"))
                                } else if self.error.is_some() {
                                    button.icon("circle-alert").label(t("Try again"))
                                } else {
                                    button.icon("save").label(t("Save"))
                                }
                            })
                            .disabled(self.pending || !dirty || number_invalid)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}

/// `PasskeyLinkFlow`: asks before making a passkey link, then shows it once
/// with a button to copy it; the server keeps only its hash. Without a user
/// it makes an invite (`InviteDialog`), a link to a new account.
struct PasskeyLinkDialog {
    user: Option<AdminUser>,
    link: Option<PasskeyLink>,
    pending: bool,
    copy: Feedback,
}

impl ModalView for PasskeyLinkDialog {
    fn request_dismiss(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.pending
    }
}

impl PasskeyLinkDialog {
    fn open(user: Option<AdminUser>, window: &mut Window, cx: &mut App) {
        let view = cx.new(|_| Self {
            user,
            link: None,
            pending: false,
            copy: Feedback::Idle,
        });
        dialog::open(view, window, cx);
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        if self.pending {
            return;
        }
        self.pending = true;
        cx.notify();
        let id = self.user.as_ref().map(|user| user.id.clone());
        let task = runtime::io(async move {
            match id {
                Some(id) => api.create_passkey_link(&id).await,
                None => api.create_invite().await,
            }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.pending = false;
                match result {
                    Ok(link) => this.link = Some(link),
                    Err(error) => toast::error(error_text(&error, "Couldn't create the link"), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for PasskeyLinkDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let id = cx.entity_id();
        let username = self.user.as_ref().map(|user| user.username.clone());
        let panel = dialog::panel_secondary(440., cx);
        let Some(link) = self.link.clone() else {
            let (title, description) = match &username {
                Some(username) => (
                    tf(
                        "Create a passkey link for {username}?",
                        &[("username", username)],
                    ),
                    t(
                        "Whoever opens the link can add a passkey to this account and sign in. It replaces any earlier link for this account.",
                    ),
                ),
                None => (
                    t("Invite someone"),
                    t(
                        "Create a link that lets one person make an account here with a username and a passkey.",
                    ),
                ),
            };
            return panel
                .child(dialog::header(title, Some(description), cx).pt_4())
                .child(
                    dialog::footer()
                        .pb_4()
                        .child(
                            Button::new("link-cancel")
                                .ghost()
                                .label(t("Cancel"))
                                .disabled(self.pending)
                                .on_click(move |_, window, cx| dialog::close(id, window, cx)),
                        )
                        .child(
                            Button::new("link-create")
                                .map(|button| {
                                    if self.pending {
                                        button.loading(true).label(t("Creating…"))
                                    } else {
                                        button.icon("link").label(t("Create link"))
                                    }
                                })
                                .disabled(self.pending)
                                .on_click(cx.listener(|this, _, _, cx| this.create(cx))),
                        ),
                );
        };
        let (title, description) = match &username {
            Some(username) => (
                tf("Passkey link for {username}", &[("username", username)]),
                t(
                    "Send them this link. It lets them add a passkey and sign in. It works once, for an hour, and you can't see it again after closing this.",
                ),
            ),
            None => (
                t("Invite link"),
                t(
                    "Send this link to the person you're inviting. It works once, for 7 days, and you can't see it again after closing this.",
                ),
            ),
        };
        let url = link.url.clone();
        let view = cx.weak_entity();
        panel
            .child(dialog::header(title, Some(description), cx).pt_4())
            .child(
                dialog::body().flex().flex_col().gap_3().child(
                    div()
                        .p_3()
                        .rounded(px(RADIUS_MD))
                        .bg(p.surface_sunken)
                        .text_color(p.foreground)
                        .fs_sm()
                        .mono()
                        .child(link.url),
                ),
            )
            .child(
                dialog::footer()
                    .pb_4()
                    .child(
                        Button::new("link-done")
                            .ghost()
                            .label(t("Done"))
                            .on_click(move |_, window, cx| dialog::close(id, window, cx)),
                    )
                    .child(
                        Button::new("link-copy")
                            .map(|button| match self.copy {
                                Feedback::Success => button.icon("check").label(t("Copied")),
                                _ => button.icon("copy").label(t("Copy link")),
                            })
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                Feedback::run(
                                    view.clone(),
                                    |this| &mut this.copy,
                                    Task::ready(Ok(())),
                                    cx,
                                )
                                .detach();
                            }),
                    ),
            )
    }
}

/// `formatUsage`.
fn usage(used: u64, quota: Option<u64>) -> String {
    match quota {
        None => tf("{used} used", &[("used", &format::bytes(used))]).to_string(),
        Some(quota) => format!("{} / {}", format::bytes(used), format::bytes(quota)),
    }
}

/// `storageUsageTone`: warning from 80%, danger from 95%.
fn usage_tone(used: u64, quota: Option<u64>) -> Tone {
    match quota.filter(|quota| *quota > 0) {
        Some(quota) if used as f64 / quota as f64 >= 0.95 => Tone::Danger,
        Some(quota) if used as f64 / quota as f64 >= 0.8 => Tone::Warning,
        _ => Tone::Neutral,
    }
}

/// `formatQuotaGiB`.
fn quota_text(bytes: Option<u64>) -> String {
    bytes
        .map(|bytes| (bytes as f64 / GIB).to_string())
        .unwrap_or_default()
}

/// The quota's `<input type="number" min="1" step="1">` reports a range or
/// step mismatch, which keeps the web's submit button disabled.
fn number_invalid(text: &str) -> bool {
    text.trim()
        .parse::<f64>()
        .is_ok_and(|value| value < 1. || value.fract() != 0.)
}

/// `parseQuotaGiB`: blank is unlimited.
fn parse_quota(text: &str) -> Result<Option<u64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let invalid = || {
        t("Quota must be blank or a positive GiB value within the safe integer range.").to_string()
    };
    let gib: f64 = text.parse().map_err(|_| invalid())?;
    let bytes = (gib * GIB).round();
    if !gib.is_finite() || gib <= 0. || bytes <= 0. || bytes > MAX_SAFE {
        return Err(invalid());
    }
    Ok(Some(bytes as u64))
}
