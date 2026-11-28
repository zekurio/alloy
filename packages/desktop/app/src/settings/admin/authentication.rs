//! Settings › Administration › Authentication (`AdminAuthPanel`): the
//! sign-in toggles (`AuthSettingsContent`), which save at once, and the
//! single sign-on provider (`OidcSettings`, `admin-oidc-fields.tsx`), a form
//! in the save bar.

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reqwest::Method;
use serde_json::{Map, Value, json};

use super::{SaveBarForm, frame, pending, reset_button, resettable_select};
use crate::api::admin::{AdminConfig, OidcConfig};
use crate::i18n::{t, tf};
use crate::settings::admin as admin_config;
use crate::settings::panel::{
    Feedback, HasPopups, Popups, Row, sections, select, subsection, text,
};
use crate::settings::save::FormSnapshot;
use crate::theme::ActivePalette;
use crate::ui::controls::{SelectOption, Switch, Tone, callout, setting_rows};
use crate::ui::text_field::TextField;
use crate::ui::toast;
use crate::ui::{Button, ButtonSize, TextScale};

/// `AUTH_TOGGLES`.
#[derive(Clone, Copy, PartialEq)]
enum AuthToggle {
    OpenRegistrations,
    PasskeyEnabled,
    RequireAuthToBrowse,
}

impl AuthToggle {
    const ALL: [AuthToggle; 3] = [
        Self::OpenRegistrations,
        Self::PasskeyEnabled,
        Self::RequireAuthToBrowse,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::OpenRegistrations => "openRegistrations",
            Self::PasskeyEnabled => "passkeyEnabled",
            Self::RequireAuthToBrowse => "requireAuthToBrowse",
        }
    }

    fn label(self) -> SharedString {
        match self {
            Self::OpenRegistrations => t("Open registrations"),
            Self::PasskeyEnabled => t("Passkeys"),
            Self::RequireAuthToBrowse => t("Require sign-in to browse"),
        }
    }

    fn description(self) -> SharedString {
        match self {
            Self::OpenRegistrations => t(
                "Let anyone create an account with a passkey. Single sign-on has its own Create accounts setting.",
            ),
            Self::PasskeyEnabled => {
                t("Enable password-free sign-in and registration with passkeys.")
            }
            Self::RequireAuthToBrowse => {
                t("Redirect signed-out visitors to login before they can browse.")
            }
        }
    }

    fn value(self, config: &AdminConfig) -> bool {
        match self {
            Self::OpenRegistrations => config.open_registrations,
            Self::PasskeyEnabled => config.passkey_enabled,
            Self::RequireAuthToBrowse => config.require_auth_to_browse,
        }
    }
}

/// `TEXT_FIELDS`: each holds only a saved value; empty shows the default.
/// Reads one text field of the saved config.
type ReadField = fn(&OidcConfig) -> Option<&str>;

const TEXT_FIELDS: [(&str, ReadField); 11] = [
    ("displayName", |oidc| Some(&oidc.display_name)),
    ("clientId", |oidc| Some(&oidc.client_id)),
    ("issuerUrl", |oidc| oidc.issuer_url.as_deref()),
    ("authorizationUrl", |oidc| oidc.authorization_url.as_deref()),
    ("tokenUrl", |oidc| oidc.token_url.as_deref()),
    ("userInfoUrl", |oidc| oidc.user_info_url.as_deref()),
    ("uidClaim", |oidc| Some(&oidc.uid_claim)),
    ("usernameClaim", |oidc| Some(&oidc.username_claim)),
    ("avatarClaim", |oidc| Some(&oidc.avatar_claim)),
    ("quotaClaim", |oidc| Some(&oidc.quota_claim)),
    ("roleClaim", |oidc| Some(&oidc.role_claim)),
];
const DISPLAY_NAME: usize = 0;
const CLIENT_ID: usize = 1;
const ISSUER_URL: usize = 2;
const AUTHORIZATION_URL: usize = 3;
const TOKEN_URL: usize = 4;
const USER_INFO_URL: usize = 5;
const UID_CLAIM: usize = 6;
const USERNAME_CLAIM: usize = 7;
const AVATAR_CLAIM: usize = 8;
const QUOTA_CLAIM: usize = 9;
const ROLE_CLAIM: usize = 10;

const CLIENT_SECRET_POST: &str = "client_secret_post";
const CLIENT_SECRET_BASIC: &str = "client_secret_basic";
const OIDC_CALLBACK_PATH: &str = "/api/auth/oauth2/callback/oidc";

/// The provider's switches and choices (`OidcDraft` without its text).
#[derive(Clone, PartialEq)]
struct Choices {
    enabled: bool,
    allow_sign_up: bool,
    manage_usernames: bool,
    pkce: bool,
    fetch_user_info: bool,
    token_auth_method: String,
    /// Drop the secret saved here, so the environment's applies again.
    drop_secret: bool,
}

/// `OidcDraft`.
#[derive(Clone, PartialEq)]
struct OidcDraft {
    text: Vec<String>,
    scopes: String,
    client_secret: String,
    choices: Choices,
}

pub struct AdminAuthPanel {
    config: Option<Rc<AdminConfig>>,
    /// The sign-in toggle being saved.
    pending_toggle: Option<AuthToggle>,
    text: Vec<Entity<InputState>>,
    scopes: Entity<InputState>,
    secret: Entity<InputState>,
    choices: Choices,
    secret_placeholder: SharedString,
    advanced_open: bool,
    saving: bool,
    copy: Feedback,
    popups: Popups,
    form: SaveBarForm,
    _subscriptions: Vec<Subscription>,
}

impl HasPopups for AdminAuthPanel {
    fn popups(&mut self) -> &mut Popups {
        &mut self.popups
    }
}

impl AdminAuthPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text: Vec<_> = TEXT_FIELDS
            .iter()
            .map(|_| cx.new(|cx| InputState::new(window, cx)))
            .collect();
        let scopes = cx.new(|cx| InputState::new(window, cx));
        let secret = cx.new(|cx| InputState::new(window, cx).masked(true));
        let subscriptions = text
            .iter()
            .chain([&scopes, &secret])
            .map(|input| {
                cx.subscribe(input, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                })
            })
            .collect();
        admin_config::load(cx);
        admin_config::observe(window, cx, Self::adopt);
        Self {
            config: None,
            pending_toggle: None,
            text,
            scopes,
            secret,
            choices: Choices {
                enabled: false,
                allow_sign_up: false,
                manage_usernames: false,
                pkce: true,
                fetch_user_info: true,
                token_auth_method: CLIENT_SECRET_POST.into(),
                drop_secret: false,
            },
            secret_placeholder: SharedString::default(),
            advanced_open: false,
            saving: false,
            copy: Feedback::Idle,
            popups: Popups::default(),
            form: SaveBarForm::new("admin-oidc", cx),
            _subscriptions: subscriptions,
        }
    }

    /// The form takes over a refetched config only while untouched.
    fn adopt(&mut self, config: Rc<AdminConfig>, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = &config.defaults.oidc;
        for ((_, value), input) in TEXT_FIELDS.iter().zip(&self.text) {
            let placeholder = value(defaults).unwrap_or_default().to_owned();
            input.update(cx, |input, cx| {
                input.set_placeholder(placeholder, window, cx)
            });
        }
        let scopes = defaults.scopes.join(" ");
        self.scopes
            .update(cx, |input, cx| input.set_placeholder(scopes, window, cx));
        if self.config.is_none() || !self.dirty(cx) {
            self.reset(draft_from_config(&config.oidc, defaults), window, cx);
        }
        self.config = Some(config);
        cx.notify();
    }

    fn reset(&mut self, draft: OidcDraft, window: &mut Window, cx: &mut Context<Self>) {
        for (input, value) in self.text.iter().zip(draft.text) {
            input.update(cx, |input, cx| input.set_value(value, window, cx));
        }
        self.scopes
            .update(cx, |input, cx| input.set_value(draft.scopes, window, cx));
        self.secret.update(cx, |input, cx| {
            input.set_value(draft.client_secret, window, cx)
        });
        self.choices = draft.choices;
    }

    fn draft(&self, cx: &App) -> OidcDraft {
        OidcDraft {
            text: self
                .text
                .iter()
                .map(|input| input.read(cx).value().to_string())
                .collect(),
            scopes: self.scopes.read(cx).value().to_string(),
            client_secret: self.secret.read(cx).value().to_string(),
            choices: self.choices.clone(),
        }
    }

    fn dirty(&self, cx: &App) -> bool {
        self.config.as_ref().is_some_and(|config| {
            self.draft(cx) != draft_from_config(&config.oidc, &config.defaults.oidc)
        })
    }

    fn set_toggle(&mut self, toggle: AuthToggle, enabled: bool, cx: &mut Context<Self>) {
        if self.pending_toggle.is_some() {
            return;
        }
        self.pending_toggle = Some(toggle);
        cx.notify();
        let task = admin_config::save(
            Method::PATCH,
            "auth-config",
            json!({ toggle.key(): enabled }),
            true,
            cx,
        );
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.pending_toggle = None;
                if let Err(error) = result {
                    toast::error(error, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<Result<(), String>> {
        let patch = patch_from_draft(&self.draft(cx));
        self.saving = true;
        cx.notify();
        let task = admin_config::save(Method::PUT, "oidc", patch, true, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.saving = false;
                if let Ok(config) = &result {
                    this.reset(
                        draft_from_config(&config.oidc, &config.defaults.oidc),
                        window,
                        cx,
                    );
                }
                cx.notify();
            })
            .ok();
            result.map(|_| ())
        })
    }

    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(config) = self.config.clone() {
            self.reset(
                draft_from_config(&config.oidc, &config.defaults.oidc),
                window,
                cx,
            );
        }
    }

    fn set_choice(&mut self, change: impl FnOnce(&mut Choices), cx: &mut Context<Self>) {
        change(&mut self.choices);
        cx.notify();
    }

    /// `ToggleRow`.
    fn toggle_row(
        &self,
        id: &'static str,
        title: SharedString,
        description: SharedString,
        checked: bool,
        change: fn(&mut Choices, bool),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let view = cx.weak_entity();
        Row::new(title)
            .description(description)
            .align_start()
            .control(Switch::new(id, checked).on_change(move |value, _, cx| {
                view.update(cx, |this, cx| {
                    this.set_choice(|choices| change(choices, value), cx)
                })
                .ok();
            }))
            .into_any_element()
    }

    /// `TextRow`: URLs get the wide input; names and claims the narrow one.
    fn text_row(
        &self,
        index: usize,
        title: SharedString,
        description: Option<AnyElement>,
        wide: bool,
    ) -> Row {
        text_row(&self.text[index], title, description, wide)
    }

    /// `ClientSecretRow`.
    fn secret_row(
        &self,
        config: &AdminConfig,
        draft: &OidcDraft,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = cx.palette().clone();
        let defaults = &config.defaults.oidc;
        let source = config.oidc.client_secret_source.as_deref();
        let default_source = defaults.client_secret_source.as_deref();
        let drop = draft.choices.drop_secret;
        let saved_here = source == Some("settings") && !drop;
        let available = if !draft.client_secret.trim().is_empty() {
            true
        } else if drop {
            default_source.is_some()
        } else {
            source.is_some()
        };
        let description = saved_here.then(|| {
            let hover = p.foreground;
            let secret = self.secret.clone();
            div()
                .id("oidc-drop-secret")
                .text_color(p.foreground_dim)
                .underline()
                .cursor_pointer()
                .hover(move |style| style.text_color(hover))
                .child(if default_source == Some("environment") {
                    t("Use the secret from the environment")
                } else {
                    t("Remove the saved secret")
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    secret.update(cx, |input, cx| input.set_value("", window, cx));
                    this.set_choice(|choices| choices.drop_secret = true, cx);
                }))
                .into_any_element()
        });
        text_row(&self.secret, t("Client secret"), description, true)
            .when(draft.choices.enabled && !available, |row| {
                row.footer(callout(
                    Tone::Info,
                    Some("info"),
                    div().fs_xs().child(t(
                        "Sign-in stays off until the provider has a client secret.",
                    )),
                    cx,
                ))
            })
            .into_any_element()
    }

    /// `CallbackUrlRow`.
    fn callback_row(&self, config: &AdminConfig, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.palette().clone();
        let url = format!(
            "{}{OIDC_CALLBACK_PATH}",
            config.auth_base_url.trim_end_matches('/')
        );
        let copied = url.clone();
        let view = cx.weak_entity();
        let button = Button::new("oidc-copy-callback")
            .outline()
            .size(ButtonSize::Icon)
            .map(|button| match &self.copy {
                Feedback::Success => button.icon("check").tooltip(t("Copied")),
                Feedback::Error(message) => button.icon("circle-alert").tooltip(message.clone()),
                _ => button.icon("copy").tooltip(t("Copy callback URL")),
            })
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                Feedback::run(view.clone(), |this| &mut this.copy, Task::ready(Ok(())), cx)
                    .detach();
            });
        Row::new(t("Callback URL"))
            .description(
                div()
                    .child(t("Register this redirect URI with the provider."))
                    .child(div().mt_1().mono().text_color(p.foreground).child(url)),
            )
            .align_start()
            .control(button)
            .into_any_element()
    }

    /// `TokenAuthMethodRow`.
    fn token_auth_row(&self, defaults: &OidcConfig, cx: &mut Context<Self>) -> AnyElement {
        let value = self.choices.token_auth_method.clone();
        let default = defaults.token_auth_method.clone();
        let view = cx.weak_entity();
        let reset = reset_button(
            "oidc-token-auth-reset",
            value != default,
            &token_auth_label(&default),
            false,
            move |_, cx| {
                let default = default.clone();
                view.update(cx, |this, cx| {
                    this.set_choice(|choices| choices.token_auth_method = default, cx)
                })
                .ok();
            },
        );
        let view = cx.weak_entity();
        Row::new(t("Token auth method"))
            .label()
            .description(t(
                "How Alloy sends the client secret to the token endpoint.",
            ))
            .control(resettable_select(
                select("oidc-token-auth", Some(value), &self.popups, cx)
                    .options([CLIENT_SECRET_POST, CLIENT_SECRET_BASIC].map(|method| {
                        SelectOption::new(method.to_owned(), token_auth_label(method))
                    }))
                    .on_select(move |method, _, cx| {
                        view.update(cx, |this, cx| {
                            this.set_choice(|choices| choices.token_auth_method = method, cx)
                        })
                        .ok();
                    }),
                224.,
                reset,
            ))
            .into_any_element()
    }

    /// `SignUpNotice`: open registrations doesn't close single sign-on
    /// sign-up, so say so while the provider still creates accounts.
    fn sign_up_notice(config: &AdminConfig, cx: &App) -> Option<Div> {
        (!config.open_registrations && config.oidc.enabled && config.oidc.allow_sign_up).then(|| {
            callout(
                Tone::Info,
                Some("info"),
                div().fs_xs().child(tf(
                    "Open registrations is off, but {provider} still creates accounts on first sign-in. Turn off Create accounts under Single sign-on to stop it.",
                    &[("provider", &config.oidc.display_name)],
                )),
                cx,
            )
            .mt_3()
        })
    }
}

impl Render for AdminAuthPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(config) = self.config.clone() else {
            return pending(cx);
        };
        let defaults = config.defaults.oidc.clone();
        let draft = self.draft(cx);
        let snapshot = FormSnapshot {
            dirty: self.dirty(cx),
            saving: self.saving,
            valid: true,
        };
        self.form.sync(snapshot, Self::save, Self::discard, cx);
        let placeholder = secret_placeholder(&config, &draft);
        if self.secret_placeholder != placeholder {
            self.secret_placeholder = placeholder.clone();
            self.secret.update(cx, |input, cx| {
                input.set_placeholder(placeholder, window, cx)
            });
        }

        let toggles = AuthToggle::ALL.map(|toggle| {
            let view = cx.weak_entity();
            Row::new(toggle.label())
                .description(toggle.description())
                .align_start()
                .control(
                    Switch::new(toggle.key(), toggle.value(&config))
                        .disabled(self.pending_toggle == Some(toggle))
                        .on_change(move |enabled, _, cx| {
                            view.update(cx, |this, cx| this.set_toggle(toggle, enabled, cx))
                                .ok();
                        }),
                )
                .into_any_element()
        });
        let sign_in = subsection(
            t("Sign-in"),
            text(t("Who can create an account and how they authenticate.")),
            None,
            cx,
        )
        .child(setting_rows(toggles, cx))
        .children(Self::sign_up_notice(&config, cx));

        let name = draft.text[DISPLAY_NAME].trim();
        let name = if name.is_empty() {
            defaults.display_name.as_str()
        } else {
            name
        };
        let rows = vec![
            self.toggle_row(
                "oidc-enabled",
                t("Enabled"),
                t("Show the sign-in button for this provider."),
                self.choices.enabled,
                |choices, value| choices.enabled = value,
                cx,
            ),
            self.toggle_row(
                "oidc-allow-sign-up",
                t("Create accounts"),
                t("Give people an account on their first sign-in. When off, only accounts that are already linked can sign in."),
                self.choices.allow_sign_up,
                |choices, value| choices.allow_sign_up = value,
                cx,
            ),
            self.toggle_row(
                "oidc-manage-usernames",
                t("Manage usernames"),
                t("Set linked accounts' usernames from the username claim on every sign-in. People can't change them here."),
                self.choices.manage_usernames,
                |choices, value| choices.manage_usernames = value,
                cx,
            ),
            self.text_row(
                DISPLAY_NAME,
                t("Display name"),
                text(tf("Shown on the button as Continue with {name}.", &[("name", &name)])),
                false,
            )
            .into_any_element(),
            self.text_row(
                ISSUER_URL,
                t("Issuer URL"),
                text(if defaults.issuer_url.is_some() {
                    t("Set by ALLOY_OIDC_ISSUER_URL. You can replace it here; to use the endpoints under Advanced instead, unset the variable.")
                } else {
                    t("The provider's issuer or the full URL of its discovery document.")
                }),
                true,
            )
            .into_any_element(),
            self.text_row(CLIENT_ID, t("Client ID"), None, true).into_any_element(),
            self.secret_row(&config, &draft, cx),
            self.callback_row(&config, cx),
        ];
        let single_sign_on = subsection(
            t("Single sign-on"),
            text(t(
                "Sign in through an OpenID Connect provider. Empty fields use their default, shown as the placeholder.",
            )),
            None,
            cx,
        )
        .child(setting_rows(rows, cx));

        let open = self.advanced_open;
        let advanced = subsection(
            t("Advanced"),
            text(t(
                "Endpoints are only needed when the provider has no discovery document. Claims name the profile fields Alloy reads.",
            )),
            Some(
                Button::new("oidc-advanced")
                    .secondary()
                    .label(if open { t("Hide") } else { t("Show") })
                    .trailing_icon(if open { "chevron-up" } else { "chevron-down" })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.advanced_open = !this.advanced_open;
                        cx.notify();
                    }))
                    .into_any_element(),
            ),
            cx,
        )
        .when(open, |this| {
            let rows = vec![
                self.text_row(AUTHORIZATION_URL, t("Authorization URL"), None, true).into_any_element(),
                self.text_row(TOKEN_URL, t("Token URL"), None, true).into_any_element(),
                self.text_row(USER_INFO_URL, t("User info URL"), None, true).into_any_element(),
                text_row(&self.scopes, t("Scopes"), text(t("Separate scopes with spaces.")), false).into_any_element(),
                self.token_auth_row(&defaults, cx),
                self.toggle_row(
                    "oidc-pkce",
                    t("PKCE"),
                    t("Secure the authorization flow with Proof Key for Code Exchange."),
                    self.choices.pkce,
                    |choices, value| choices.pkce = value,
                    cx,
                ),
                self.toggle_row(
                    "oidc-fetch-user-info",
                    t("Fetch user info"),
                    t("Read claims from the user info endpoint as well as the ID token."),
                    self.choices.fetch_user_info,
                    |choices, value| choices.fetch_user_info = value,
                    cx,
                ),
                self.text_row(
                    UID_CLAIM,
                    t("UID claim"),
                    text(t("Identifies the account at the provider. Changing it breaks existing links.")),
                    false,
                )
                .into_any_element(),
                self.text_row(
                    USERNAME_CLAIM,
                    t("Username claim"),
                    text(t(
                        "Suggests the username for new accounts, and sets it on every sign-in while usernames are managed.",
                    )),
                    false,
                )
                .into_any_element(),
                self.text_row(
                    AVATAR_CLAIM,
                    t("Avatar claim"),
                    text(t("Profile picture URL, imported for accounts without an avatar.")),
                    false,
                )
                .into_any_element(),
                self.text_row(QUOTA_CLAIM, t("Quota claim"), text(t("Storage quota in GiB for new accounts.")), false)
                    .into_any_element(),
                self.text_row(
                    ROLE_CLAIM,
                    t("Role claim"),
                    text(t("Sets the role to admin or user on every sign-in.")),
                    false,
                )
                .into_any_element(),
            ];
            this.child(setting_rows(rows, cx))
        });

        frame(
            sections()
                .child(sign_in)
                .child(single_sign_on)
                .child(advanced),
            cx,
        )
    }
}

/// `TextRow`.
fn text_row(
    input: &Entity<InputState>,
    title: SharedString,
    description: Option<AnyElement>,
    wide: bool,
) -> Row {
    Row::new(title)
        .label()
        .when_some(description, |row, description| row.description(description))
        .control(
            div()
                .w(px(if wide { 384. } else { 224. }))
                .child(TextField::new(input)),
        )
}

fn text_value(value: Option<&str>, default: Option<&str>) -> String {
    match value {
        Some(value) if Some(value) != default => value.to_owned(),
        _ => String::new(),
    }
}

/// `draftFromConfig`.
fn draft_from_config(config: &OidcConfig, defaults: &OidcConfig) -> OidcDraft {
    let scopes = config.scopes.join(" ");
    OidcDraft {
        text: TEXT_FIELDS
            .iter()
            .map(|(_, value)| text_value(value(config), value(defaults)))
            .collect(),
        scopes: if scopes == defaults.scopes.join(" ") {
            String::new()
        } else {
            scopes
        },
        client_secret: String::new(),
        choices: Choices {
            enabled: config.enabled,
            allow_sign_up: config.allow_sign_up,
            manage_usernames: config.manage_usernames,
            pkce: config.pkce,
            fetch_user_info: config.fetch_user_info,
            token_auth_method: config.token_auth_method.clone(),
            drop_secret: false,
        },
    }
}

/// `patchFromDraft`: a field left empty falls back to its default.
fn patch_from_draft(draft: &OidcDraft) -> Value {
    let choices = &draft.choices;
    let mut patch = Map::new();
    patch.insert("enabled".into(), choices.enabled.into());
    patch.insert("allowSignUp".into(), choices.allow_sign_up.into());
    patch.insert("manageUsernames".into(), choices.manage_usernames.into());
    patch.insert("pkce".into(), choices.pkce.into());
    patch.insert("fetchUserInfo".into(), choices.fetch_user_info.into());
    patch.insert(
        "tokenAuthMethod".into(),
        choices.token_auth_method.clone().into(),
    );
    for ((key, _), value) in TEXT_FIELDS.iter().zip(&draft.text) {
        let value = value.trim();
        if !value.is_empty() {
            patch.insert((*key).into(), value.into());
        }
    }
    let scopes: Vec<&str> = draft.scopes.split_whitespace().collect();
    if !scopes.is_empty() {
        patch.insert("scopes".into(), scopes.into());
    }
    let secret = draft.client_secret.trim();
    if !secret.is_empty() {
        patch.insert("clientSecret".into(), secret.into());
    } else if choices.drop_secret {
        patch.insert("clientSecret".into(), Value::Null);
    }
    Value::Object(patch)
}

/// What the empty secret field says about the secret in use.
fn secret_placeholder(config: &AdminConfig, draft: &OidcDraft) -> SharedString {
    let source = config.oidc.client_secret_source.as_deref();
    let drop = draft.choices.drop_secret;
    if source == Some("settings") && !drop {
        t("Unchanged")
    } else if source == Some("environment")
        || (drop && config.defaults.oidc.client_secret_source.as_deref() == Some("environment"))
    {
        t("Set by ALLOY_OIDC_CLIENT_SECRET")
    } else {
        t("Not set")
    }
}

fn token_auth_label(method: &str) -> String {
    if method == CLIENT_SECRET_BASIC {
        t("Client secret basic").to_string()
    } else {
        t("Client secret post").to_string()
    }
}
