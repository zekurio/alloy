//! Settings › Profile (`ProfilePanel`): the live profile preview whose
//! banner and avatar open the media menu or the crop dialog
//! (`ProfileCard`, `useProfileMedia`), and the identity fields, which save
//! through the dialog's save bar.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::api::account::{ProfileMedia, UserPatch};
use crate::app::AppState;
use crate::components::image_crop::{CropMode, ImageCropDialog};
use crate::i18n::{t, tf};
use crate::runtime;
use crate::settings::panel;
use crate::settings::save::{FormSnapshot, SettingsSave};
use crate::theme::{ActivePalette, color};
use crate::ui::controls::{field_error, field_label};
use crate::ui::menu::{Menu, MenuAlign, MenuEntry};
use crate::ui::text_field::TextField;
use crate::ui::toast;
use crate::ui::{RADIUS_LG, TextScale, avatar, banner_gradient, icon, icon_sized, remote_image};

const FORM_ID: &str = "profile";
const USERNAME_MAX_LENGTH: usize = 24;
const DISPLAY_NAME_MAX_LENGTH: usize = 48;

#[derive(Clone, Debug, Default, PartialEq)]
struct Identity {
    username: String,
    display_name: String,
}

impl Identity {
    fn normalized(&self) -> Self {
        Self {
            username: self.username.trim().to_owned(),
            display_name: self.display_name.trim().to_owned(),
        }
    }

    /// The fields that differ from `saved` (`profileIdentityPatch`). An
    /// empty display name is a change: it clears the name.
    fn patch(&self, saved: &Identity) -> UserPatch {
        let (current, saved) = (self.normalized(), saved.normalized());
        UserPatch {
            username: (current.username != saved.username).then_some(current.username),
            display_name: (current.display_name != saved.display_name)
                .then_some(current.display_name),
            ..UserPatch::default()
        }
    }
}

fn is_empty(patch: &UserPatch) -> bool {
    patch.username.is_none() && patch.display_name.is_none()
}

fn validate_display_name(value: &str) -> Option<SharedString> {
    let trimmed = value.trim();
    if trimmed.encode_utf16().count() > DISPLAY_NAME_MAX_LENGTH {
        return Some(tf(
            "Display name can be at most {max} characters",
            &[("max", &DISPLAY_NAME_MAX_LENGTH)],
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Some(t("Display name can't contain control characters"));
    }
    None
}

fn validate_username(value: &str) -> Option<SharedString> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Some(t("Username can't be empty"));
    }
    if trimmed.encode_utf16().count() > USERNAME_MAX_LENGTH {
        return Some(tf(
            "Username can be at most {max} characters",
            &[("max", &USERNAME_MAX_LENGTH)],
        ));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c == '/' || c == '\\')
    {
        return Some(t("Username can't contain slashes or control characters"));
    }
    None
}

/// A preview zone's media menu, open at the click point.
#[derive(Clone, Copy)]
struct MenuAt {
    kind: ProfileMedia,
    at: Point<Pixels>,
}

pub struct ProfilePanel {
    display_name: Entity<InputState>,
    username: Entity<InputState>,
    /// A field shows its error once edited or left, or after a save
    /// attempt.
    touched: [bool; 2],
    submitted: bool,
    saving: bool,
    /// An upload or removal is in flight.
    uploading: bool,
    menu: Option<MenuAt>,
    banner_bounds: Rc<Cell<Bounds<Pixels>>>,
    avatar_bounds: Rc<Cell<Bounds<Pixels>>>,
    _subscriptions: Vec<Subscription>,
}

impl ProfilePanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let saved = Self::saved(cx);
        let display_name = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(saved.display_name.clone(), window, cx);
            state
        });
        let username = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(saved.username.clone(), window, cx);
            state
        });
        let subscriptions = [(&display_name, 0), (&username, 1)]
            .into_iter()
            .map(|(state, index)| {
                cx.subscribe_in(
                    state,
                    window,
                    move |this, state, event, window, cx| match event {
                        // Editing a field shows its error at once, as the
                        // web form marks a changed field touched. A value
                        // set back to the saved one (discard, save) isn't
                        // an edit.
                        InputEvent::Change => {
                            let saved = Self::saved(cx);
                            let saved = [saved.display_name, saved.username];
                            if *state.read(cx).value() != *saved[index] {
                                this.touched[index] = true;
                            }
                            this.sync(cx);
                        }
                        InputEvent::Blur => {
                            this.touched[index] = true;
                            cx.notify();
                        }
                        // Enter saves through the save bar, like its Save button.
                        InputEvent::PressEnter { .. } => SettingsSave::save_all(window, cx),
                        InputEvent::Focus => {}
                    },
                )
            })
            .collect();
        cx.on_release(|_, cx| SettingsSave::unregister(FORM_ID, cx))
            .detach();
        let mut panel = Self {
            display_name,
            username,
            touched: [false; 2],
            submitted: false,
            saving: false,
            uploading: false,
            menu: None,
            banner_bounds: Rc::default(),
            avatar_bounds: Rc::default(),
            _subscriptions: subscriptions,
        };
        panel.sync(cx);
        panel
    }

    /// The values the session has, which the form compares against.
    fn saved(cx: &App) -> Identity {
        AppState::user(cx)
            .map(|user| Identity {
                username: user.username,
                display_name: user.display_name.unwrap_or_default(),
            })
            .unwrap_or_default()
    }

    fn current(&self, cx: &App) -> Identity {
        Identity {
            username: self.username.read(cx).value().to_string(),
            display_name: self.display_name.read(cx).value().to_string(),
        }
    }

    fn username_managed(cx: &App) -> bool {
        AppState::user(cx).is_some_and(|user| user.oidc_managed.username)
    }

    fn errors(&self, cx: &App) -> [Option<SharedString>; 2] {
        let current = self.current(cx);
        [
            validate_display_name(&current.display_name),
            (!Self::username_managed(cx))
                .then(|| validate_username(&current.username))
                .flatten(),
        ]
    }

    /// Reports the form's state to the save bar.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let dirty = !is_empty(&self.current(cx).patch(&Self::saved(cx)));
        let valid = self.errors(cx).iter().all(Option::is_none);
        let save_entity = cx.entity().downgrade();
        let discard_entity = save_entity.clone();
        SettingsSave::register(
            FORM_ID,
            FormSnapshot {
                dirty,
                saving: self.saving,
                valid,
            },
            Rc::new(move |window, cx| {
                save_entity
                    .update(cx, |this, cx| this.save(window, cx))
                    .unwrap_or_else(|_| Task::ready(Ok(())))
            }),
            Rc::new(move |window, cx| {
                discard_entity
                    .update(cx, |this, cx| this.discard(window, cx))
                    .ok();
            }),
            cx,
        );
        cx.notify();
    }

    fn save(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        self.submitted = true;
        let patch = self.current(cx).patch(&Self::saved(cx));
        let Some(api) = AppState::api(cx).filter(|_| !is_empty(&patch)) else {
            return Task::ready(Ok(()));
        };
        self.saving = true;
        self.sync(cx);
        let task = runtime::io(async move { api.update_user(&patch).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.saving = false;
                let result = match result {
                    Ok(user) => {
                        // Clears the touched state; the saved user becomes
                        // what the form compares against.
                        this.touched = [false; 2];
                        this.submitted = false;
                        super::apply_user(user, cx);
                        super::refresh_profile(cx);
                        Ok(())
                    }
                    Err(error) => Err(panel::error_message(&error, "Couldn't save").to_string()),
                };
                this.sync(cx);
                result
            })
            .unwrap_or(Ok(()))
        })
    }

    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved = Self::saved(cx);
        self.display_name.update(cx, |state, cx| {
            state.set_value(saved.display_name, window, cx)
        });
        self.username
            .update(cx, |state, cx| state.set_value(saved.username, window, cx));
        self.touched = [false; 2];
        self.submitted = false;
        self.sync(cx);
    }

    /// A click on a zone: the menu when it has an image, else the picker.
    fn click_zone(
        &mut self,
        kind: ProfileMedia,
        has_image: bool,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.uploading {
            return;
        }
        if has_image {
            let bounds = match kind {
                ProfileMedia::Avatar => self.avatar_bounds.get(),
                ProfileMedia::Banner => self.banner_bounds.get(),
            };
            self.menu = Some(MenuAt {
                kind,
                at: position - bounds.origin,
            });
            cx.notify();
        } else {
            self.pick(kind, window, cx);
        }
    }

    fn pick(&mut self, kind: ProfileMedia, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let path = match paths.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Err(error)) => {
                    log::warn!("Could not open the file picker: {error:#}");
                    None
                }
                _ => None,
            };
            if let Some(path) = path {
                this.update_in(cx, |this, window, cx| this.crop(kind, path, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    fn crop(
        &mut self,
        kind: ProfileMedia,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mode = match kind {
            ProfileMedia::Avatar => CropMode::Avatar,
            ProfileMedia::Banner => CropMode::Banner,
        };
        let entity = cx.entity().downgrade();
        ImageCropDialog::open(
            path,
            mode,
            move |image, _, cx| {
                let Some(api) = AppState::api(cx) else {
                    return Task::ready(Ok(()));
                };
                entity
                    .update(cx, |this, cx| {
                        this.uploading = true;
                        cx.notify();
                    })
                    .ok();
                let task = runtime::io(async move {
                    api.upload_profile_media(kind, image.bytes, image.mime)
                        .await
                });
                let entity = entity.clone();
                cx.spawn(async move |cx| {
                    let result = task.await;
                    cx.update(|cx| {
                        entity
                            .update(cx, |this, cx| {
                                this.uploading = false;
                                cx.notify();
                            })
                            .ok();
                        // The crop dialog shows a failure as a toast.
                        match result {
                            Ok(user) => {
                                super::apply_media(user, cx);
                                super::refresh_profile(cx);
                                Ok(())
                            }
                            Err(error) => {
                                Err(panel::error_message(&error, "Upload failed").to_string())
                            }
                        }
                    })
                })
            },
            window,
            cx,
        );
    }

    fn remove(&mut self, kind: ProfileMedia, cx: &mut Context<Self>) {
        let Some(api) = AppState::api(cx) else { return };
        self.uploading = true;
        let task = runtime::io(async move { api.remove_profile_media(kind).await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.uploading = false;
                match result {
                    Ok(user) => {
                        super::apply_media(user, cx);
                        super::refresh_profile(cx);
                    }
                    Err(error) => toast::error(
                        panel::error_message(
                            &error,
                            match kind {
                                ProfileMedia::Avatar => "Couldn't remove avatar",
                                ProfileMedia::Banner => "Couldn't remove banner",
                            },
                        ),
                        cx,
                    ),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The change/remove menu for `kind`, if it is open.
    fn render_menu(&self, kind: ProfileMedia, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.filter(|menu| menu.kind == kind)?;
        let (upload, remove) = match kind {
            ProfileMedia::Avatar => (t("Upload new avatar"), t("Remove avatar")),
            ProfileMedia::Banner => (t("Upload new banner"), t("Remove banner")),
        };
        let dismiss = cx.entity().downgrade();
        let pick = dismiss.clone();
        let drop = dismiss.clone();
        Some(
            div()
                .absolute()
                .left(menu.at.x)
                .top(menu.at.y)
                .child(
                    Menu::new("profile-media-menu", move |_, cx| {
                        dismiss
                            .update(cx, |this, cx| {
                                this.menu = None;
                                cx.notify();
                            })
                            .ok();
                    })
                    .blur()
                    .min_width(176.)
                    .align(MenuAlign::Start)
                    .offset(0.)
                    .entry(
                        MenuEntry::item("upload", upload, move |window, cx| {
                            pick.update(cx, |this, cx| this.pick(kind, window, cx)).ok();
                        })
                        .icon("image"),
                    )
                    .entry(
                        MenuEntry::item("remove", remove, move |_, cx| {
                            drop.update(cx, |this, cx| this.remove(kind, cx)).ok();
                        })
                        .icon("trash")
                        .destructive(),
                    ),
                )
                .into_any_element(),
        )
    }

    /// A clickable region of the preview with its hover pencil.
    fn zone(&self, kind: ProfileMedia, has_image: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, group, bounds) = match kind {
            ProfileMedia::Avatar => (
                "profile-avatar-zone",
                "profile-avatar",
                self.avatar_bounds.clone(),
            ),
            ProfileMedia::Banner => (
                "profile-banner-zone",
                "profile-banner",
                self.banner_bounds.clone(),
            ),
        };
        let shade = color::color_or("oklch(12% 0.01 250)", "#0b0d10")
            .hsla()
            .opacity(0.5);
        div()
            .id(id)
            .group(group)
            .relative()
            .when(!self.uploading, |this| {
                this.cursor_pointer().on_click(cx.listener(
                    move |this, event: &ClickEvent, window, cx| {
                        this.click_zone(kind, has_image, event.position(), window, cx)
                    },
                ))
            })
            .child(
                canvas(move |element, _, _| bounds.set(element), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(shade)
                    .opacity(0.)
                    .when(!self.uploading, |this| {
                        this.group_hover(group, |style| style.opacity(1.))
                    })
                    .map(|this| match kind {
                        ProfileMedia::Avatar => this.rounded_full(),
                        ProfileMedia::Banner => this,
                    })
                    .child(icon_sized("pencil", 16., white())),
            )
    }

    fn render_preview(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let Some(user) = AppState::user(cx) else {
            return div();
        };
        let api = AppState::api(cx);
        let resolve = |path: &Option<String>| {
            path.as_deref()
                .filter(|path| !path.is_empty())
                .and_then(|path| api.as_ref().map(|api| api.resolve(path)))
        };
        let image = resolve(&user.image);
        let banner = resolve(&user.banner);
        let identity = self.current(cx).normalized();
        let name = if identity.display_name.is_empty() {
            identity.username.clone()
        } else {
            identity.display_name.clone()
        };
        let banner_zone = self
            .zone(ProfileMedia::Banner, banner.is_some(), cx)
            .w_full()
            .aspect_ratio(4.)
            .map(|this| match &banner {
                Some(url) => this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .bg(banner_gradient(&user.id))
                        .child(remote_image(Some(url), None, ObjectFit::Cover, 0., cx))
                        // `brightness-90`: a tenth of black over the image.
                        .child(div().absolute().inset_0().bg(black().opacity(0.1))),
                ),
                None => this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(6.))
                        .fs_xs()
                        .text_color(p.foreground_faint)
                        .group_hover("profile-banner", |style| style.opacity(0.))
                        .child(icon("image").size(px(16.)))
                        .child(t("Add banner")),
                ),
            })
            .children(self.render_menu(ProfileMedia::Banner, cx));
        let avatar_zone = div()
            .relative()
            .flex_none()
            .size(px(96.))
            .mt(px(-48.))
            .child(
                // `ring-4 ring-background`: a ring outside the avatar's box.
                div()
                    .absolute()
                    .top(px(-4.))
                    .left(px(-4.))
                    .size(px(104.))
                    .rounded_full()
                    .bg(p.background),
            )
            .child(
                self.zone(ProfileMedia::Avatar, image.is_some(), cx)
                    .size(px(96.))
                    .rounded_full()
                    .child(avatar(&user.id, image.as_deref(), 96., cx))
                    .children(self.render_menu(ProfileMedia::Avatar, cx)),
            );
        div()
            .relative()
            .overflow_hidden()
            .rounded(px(RADIUS_LG))
            .bg(p.surface_sunken)
            .shadow(vec![BoxShadow {
                color: p.border.opacity(0.6),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(1.),
                inset: false,
            }])
            .child(banner_zone)
            .child(
                div()
                    .relative()
                    .flex()
                    .items_end()
                    .gap(px(16.))
                    .px(px(16.))
                    .pb(px(12.))
                    .child(avatar_zone)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pb(px(2.))
                            .child(
                                div()
                                    .truncate()
                                    .fs_base()
                                    .semibold()
                                    .text_color(p.foreground)
                                    .child(name),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .fs_xs()
                                    .text_color(p.foreground_faint)
                                    .child(identity.username),
                            ),
                    ),
            )
    }

    /// `ProfileTextField`: label, input, description, then the error.
    fn render_field(
        &self,
        label: SharedString,
        state: &Entity<InputState>,
        description: Option<SharedString>,
        error: Option<SharedString>,
        disabled: bool,
        cx: &App,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                field_label(label, true, cx)
                    .when(error.is_some(), |this| this.text_color(cx.palette().danger)),
            )
            .child(
                TextField::new(state)
                    .disabled(disabled || self.saving)
                    .invalid(error.is_some()),
            )
            .when_some(description, |this, description| {
                this.child(
                    div()
                        .fs_xs()
                        .text_color(cx.palette().foreground_dim)
                        .child(description),
                )
            })
            .when_some(error, |this, error| this.child(field_error(error, cx)))
    }
}

impl Render for ProfilePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let errors = self.errors(cx);
        let shown = |index: usize| -> Option<SharedString> {
            (self.touched[index] || self.submitted)
                .then(|| errors[index].clone())
                .flatten()
        };
        let managed = Self::username_managed(cx);
        let provider = AppState::get(cx)
            .connection
            .as_ref()
            .and_then(|connection| connection.auth.oidc.as_ref())
            .map(|oidc| oidc.display_name.clone());
        let username_note = managed.then(|| match provider {
            Some(provider) => tf(
                "Synced from {provider} each time you sign in. Change it there.",
                &[("provider", &provider)],
            ),
            None => t("Synced from your sign-in provider each time you sign in. Change it there."),
        });
        panel::sections().child(
            panel::subsection(
                t("Identity"),
                panel::text(t("How you appear to everyone else on this server.")),
                None,
                cx,
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .child(
                                div()
                                    .mb(px(8.))
                                    .flex()
                                    .items_end()
                                    .justify_between()
                                    .gap(px(12.))
                                    .child(
                                        div()
                                            .fs_sm()
                                            .semibold()
                                            .text_color(p.foreground)
                                            .child(t("Profile preview")),
                                    )
                                    .child(
                                        div()
                                            .fs_xs()
                                            .text_color(p.foreground_dim)
                                            .child(t("Click media to edit.")),
                                    ),
                            )
                            .child(self.render_preview(cx)),
                    )
                    .child(self.render_field(
                        t("Display name"),
                        &self.display_name,
                        Some(t("Shown instead of your username. Leave empty to use it.")),
                        shown(0),
                        false,
                        cx,
                    ))
                    .child(self.render_field(
                        t("Username"),
                        &self.username,
                        username_note,
                        shown(1),
                        managed,
                        cx,
                    )),
            ),
        )
    }
}
