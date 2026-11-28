//! The settings sections and their groups (`settings-search.ts` and
//! `settings-categories.tsx`): the sidebar's labels and icons, the copy and
//! keywords search matches, and the panel view behind each.

use gpui_kit::*;

use crate::i18n::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Account,
    Desktop,
    Admin,
}

impl Group {
    /// Sidebar order (`SETTINGS_GROUPS`).
    pub const ALL: [Group; 3] = [Group::Account, Group::Desktop, Group::Admin];

    pub fn label(self) -> SharedString {
        match self {
            Group::Account => t("Settings"),
            Group::Desktop => t("Desktop"),
            Group::Admin => t("Administration"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Profile,
    Account,
    Appearance,
    General,
    Storage,
    Desktop,
    DesktopQuality,
    DesktopAudio,
    DesktopApp,
    AdminBranding,
    AdminAuthentication,
    AdminUploadLimits,
    AdminTranscoding,
    AdminUsers,
    AdminGames,
    AdminWebhooks,
}

/// A phrase search matches: `english` always, plus `label` in the reader's
/// language, which is also what the sidebar shows as the match hint.
#[derive(Clone, Copy)]
struct Keyword {
    english: &'static str,
    label: &'static str,
}

/// An option name: the UI phrase itself.
const fn option(label: &'static str) -> Keyword {
    Keyword {
        english: label,
        label,
    }
}

/// An English synonym for a translated control.
const fn alias(english: &'static str, label: &'static str) -> Keyword {
    Keyword { english, label }
}

impl Section {
    pub const ALL: [Section; 16] = [
        Section::Profile,
        Section::Account,
        Section::Appearance,
        Section::General,
        Section::Storage,
        Section::Desktop,
        Section::DesktopQuality,
        Section::DesktopAudio,
        Section::DesktopApp,
        Section::AdminBranding,
        Section::AdminAuthentication,
        Section::AdminUploadLimits,
        Section::AdminTranscoding,
        Section::AdminUsers,
        Section::AdminGames,
        Section::AdminWebhooks,
    ];

    /// The web app's section id, e.g. `desktop/quality`.
    pub fn id(self) -> &'static str {
        match self {
            Section::Profile => "profile",
            Section::Account => "account",
            Section::Appearance => "appearance",
            Section::General => "general",
            Section::Storage => "storage",
            Section::Desktop => "desktop",
            Section::DesktopQuality => "desktop/quality",
            Section::DesktopAudio => "desktop/audio",
            Section::DesktopApp => "desktop/app",
            Section::AdminBranding => "admin/branding",
            Section::AdminAuthentication => "admin/authentication",
            Section::AdminUploadLimits => "admin/upload-limits",
            Section::AdminTranscoding => "admin/transcoding",
            Section::AdminUsers => "admin/users",
            Section::AdminGames => "admin/games",
            Section::AdminWebhooks => "admin/webhooks",
        }
    }

    pub fn group(self) -> Group {
        match self {
            Section::Profile
            | Section::Account
            | Section::Appearance
            | Section::General
            | Section::Storage => Group::Account,
            Section::Desktop
            | Section::DesktopQuality
            | Section::DesktopAudio
            | Section::DesktopApp => Group::Desktop,
            _ => Group::Admin,
        }
    }

    /// The lucide icon beside the section in the sidebar.
    pub fn icon(self) -> &'static str {
        match self {
            Section::Profile => "user",
            Section::Account => "shield-user",
            Section::Appearance => "palette",
            Section::General => "languages",
            Section::Storage => "database",
            Section::Desktop => "video",
            Section::DesktopQuality => "sliders-horizontal",
            Section::DesktopAudio => "volume-2",
            Section::DesktopApp => "server",
            Section::AdminBranding => "paintbrush",
            Section::AdminAuthentication => "key-round",
            Section::AdminUploadLimits => "sliders-horizontal",
            Section::AdminTranscoding => "film",
            Section::AdminUsers => "users",
            Section::AdminGames => "gamepad-2",
            Section::AdminWebhooks => "webhook",
        }
    }

    /// The English label, the catalog key of [`Self::label`].
    fn english_label(self) -> &'static str {
        match self {
            Section::Profile => "Profile",
            Section::Account => "Account",
            Section::Appearance => "Appearance",
            Section::General => "General",
            Section::Storage => "Storage",
            Section::Desktop => "Capture",
            Section::DesktopQuality => "Quality",
            Section::DesktopAudio => "Audio",
            Section::DesktopApp => "App",
            Section::AdminBranding => "Branding",
            Section::AdminAuthentication => "Authentication",
            Section::AdminUploadLimits => "Upload limits",
            Section::AdminTranscoding => "Transcoding",
            Section::AdminUsers => "Users",
            Section::AdminGames => "Games",
            Section::AdminWebhooks => "Webhooks",
        }
    }

    /// The sidebar label, which the header repeats as the section's title.
    pub fn label(self) -> SharedString {
        t(self.english_label())
    }

    fn description(self) -> &'static str {
        match self {
            Section::Profile => "Your avatar, banner, display name, and username.",
            Section::Account => {
                "Sign-in methods, sessions, and disabling or deleting your account."
            }
            Section::Appearance => "Color scheme, themes, and custom themes.",
            Section::General => "Language and announcement settings.",
            Section::Storage => "Review your storage and manage your clips.",
            Section::Desktop => "Game detection, hotkeys, sounds, and where clips are saved.",
            Section::DesktopQuality => "Resolution, frame rate, encoder, and replay buffer.",
            Section::DesktopAudio => "Devices, microphones, application streams, and volumes.",
            Section::DesktopApp => "Manage servers, startup behavior, and desktop updates.",
            Section::AdminBranding => "The server's accent color and login backdrop.",
            Section::AdminAuthentication => {
                "Registration, passkeys, browsing access, and single sign-on."
            }
            Section::AdminUploadLimits => {
                "Screenshot size and resolution, profile images, game artwork, storage quotas, and upload links."
            }
            Section::AdminTranscoding => {
                "Video codec, hardware acceleration, quality, audio, and the rendition ladder for new uploads."
            }
            Section::AdminUsers => "Edit user accounts, roles, and moderation state.",
            Section::AdminGames => "Create custom games and manage their artwork.",
            Section::AdminWebhooks => "Announce published clips to Discord or your own endpoint.",
        }
    }

    /// The section's options, then its English aliases.
    fn keywords(self) -> &'static [Keyword] {
        match self {
            Section::Profile => {
                const {
                    &[
                        option("Identity"),
                        option("Username"),
                        option("Display name"),
                        option("Avatar"),
                        option("Banner"),
                        alias("profile picture", "Avatar"),
                    ]
                }
            }
            Section::Account => {
                const {
                    &[
                        option("Passkeys"),
                        option("Recovery key"),
                        option("Linked accounts"),
                        option("Sign-in methods"),
                        option("Sessions"),
                        option("Sign out other sessions"),
                        option("Danger zone"),
                        option("Disable account"),
                        option("Delete account"),
                        alias("security", "Sign-in methods"),
                        alias("connected accounts", "Linked accounts"),
                        alias("oauth", "Linked accounts"),
                        alias("lost passkey", "Recovery key"),
                        alias("backup code", "Recovery key"),
                        alias("account recovery", "Recovery key"),
                        alias("devices", "Sessions"),
                        alias("logged in", "Sessions"),
                        alias("sign out everywhere", "Sign out other sessions"),
                        alias("deactivate", "Disable account"),
                    ]
                }
            }
            Section::Appearance => {
                const {
                    &[
                        option("Color scheme"),
                        option("System"),
                        option("Light"),
                        option("Dark"),
                        option("Sync across devices"),
                        option("Themes"),
                        option("Create theme"),
                        option("Add theme"),
                        alias("color mode", "Color scheme"),
                        alias("dark mode", "Color scheme"),
                        alias("light mode", "Color scheme"),
                        alias("other devices", "Sync across devices"),
                        alias("palette", "Themes"),
                        alias("accent color", "Create theme"),
                        alias("custom theme", "Create theme"),
                        alias("import", "Add theme"),
                        option("catppuccin"),
                        option("frappe"),
                        option("macchiato"),
                        option("mocha"),
                        option("latte"),
                        option("nord"),
                        option("one dark"),
                        option("one light"),
                        option("rose pine"),
                        option("moon"),
                        option("gruvbox"),
                    ]
                }
            }
            Section::General => {
                const {
                    &[
                        option("Language"),
                        option("Preferences"),
                        option("Clip announcements"),
                        alias("locale", "Language"),
                        alias("settings", "Preferences"),
                        alias("announcements", "Clip announcements"),
                        alias("announce clips", "Clip announcements"),
                        alias("webhooks", "Clip announcements"),
                        alias("discord", "Clip announcements"),
                    ]
                }
            }
            Section::Storage => {
                const {
                    &[
                        option("Storage"),
                        option("Storage quota (GiB)"),
                        option("Clips"),
                        option("Download clips"),
                        option("Delete clips"),
                        alias("storage usage", "Storage"),
                        alias("quota", "Storage quota (GiB)"),
                        alias("export data", "Download clips"),
                        alias("data", "Clips"),
                    ]
                }
            }
            Section::Desktop => {
                const {
                    &[
                        option("Recording"),
                        option("Game detection"),
                        option("Always record"),
                        option("Never record"),
                        option("Hotkeys"),
                        option("Clip shortcut"),
                        option("Screenshot shortcut"),
                        option("Replay buffer"),
                        option("Notification sounds"),
                        option("Sound effect"),
                        option("Capture folder"),
                        option("Disk usage"),
                        option("Storage"),
                        alias("desktop app", "Recording"),
                        alias("save hotkey", "Clip shortcut"),
                        alias("long recordings", "Recording"),
                        alias("desktop capture", "Recording"),
                        alias("manual overrides", "Game detection"),
                        alias("free space", "Disk usage"),
                        alias("clips folder", "Capture folder"),
                    ]
                }
            }
            Section::DesktopQuality => {
                const {
                    &[
                        option("Quality preset"),
                        option("Resolution"),
                        option("Frame rate"),
                        option("Bitrate"),
                        option("Video encoder"),
                        option("Codec"),
                        option("GPU"),
                        option("Replay buffer"),
                        option("Buffer storage"),
                        alias("fps", "Frame rate"),
                    ]
                }
            }
            Section::DesktopAudio => {
                const {
                    &[
                        option("Microphone"),
                        option("Volume"),
                        option("Audio source"),
                        option("Output devices"),
                        option("Input devices"),
                        option("Speakers"),
                        option("Applications"),
                    ]
                }
            }
            Section::DesktopApp => {
                const {
                    &[
                        option("Servers"),
                        option("Switch server"),
                        option("Startup & updates"),
                        option("Start Alloy when you sign in"),
                        option("Updates"),
                        option("Desktop logs"),
                        alias("desktop servers", "Servers"),
                        alias("autostart", "Start Alloy when you sign in"),
                        alias("startup", "Start Alloy when you sign in"),
                        alias("launch at login", "Start Alloy when you sign in"),
                        alias("start with windows", "Start Alloy when you sign in"),
                        alias("saved servers", "Servers"),
                    ]
                }
            }
            Section::AdminBranding => {
                const {
                    &[
                        option("Accent color"),
                        option("Light mode accent"),
                        option("Dark mode accent"),
                        option("Login"),
                        option("Login backdrop"),
                        option("Show the backdrop"),
                        option("Blur"),
                        alias("appearance", "Branding"),
                        alias("theme color", "Accent color"),
                        alias("server accent", "Accent color"),
                        alias("login page", "Login backdrop"),
                        alias("splash", "Login backdrop"),
                        alias("darkening", "Login backdrop"),
                        alias("custom backdrop", "Login backdrop"),
                        alias("regenerate", "Login backdrop"),
                        alias("branding", "Login backdrop"),
                    ]
                }
            }
            Section::AdminAuthentication => {
                const {
                    &[
                        option("Passkeys"),
                        option("Registration"),
                        option("Open registrations"),
                        option("Require sign-in to browse"),
                        option("Single sign-on"),
                        alias("auth", "Authentication"),
                        alias("oauth", "Single sign-on"),
                        alias("oidc", "Single sign-on"),
                        alias("sso", "Single sign-on"),
                        alias("registrations", "Registration"),
                        alias("passkey", "Passkeys"),
                        alias("provider", "Single sign-on"),
                    ]
                }
            }
            Section::AdminUploadLimits => {
                const {
                    &[
                        option("Screenshots"),
                        option("Screenshot size (MiB)"),
                        option("Screenshot resolution (megapixels)"),
                        option("Avatar size (MiB)"),
                        option("Profile banner size (MiB)"),
                        option("Game artwork size (MiB)"),
                        option("Default storage quota (GiB)"),
                        option("Upload link lifetime (minutes)"),
                        option("image limits"),
                        option("file size"),
                        option("megapixels"),
                        alias("quota", "Default storage quota (GiB)"),
                    ]
                }
            }
            Section::AdminTranscoding => {
                const {
                    &[
                        option("Quality"),
                        option("Audio"),
                        option("Audio bitrate"),
                        option("Video codec"),
                        option("Hardware acceleration"),
                        option("Rendition ladder"),
                        alias("renditions", "Rendition ladder"),
                        option("h264"),
                        option("hevc"),
                        option("av1"),
                        option("nvenc"),
                        option("quick sync"),
                        option("qsv"),
                        option("vaapi"),
                        option("videotoolbox"),
                        option("ffmpeg"),
                        option("jellyfin"),
                        alias("1080p", "Rendition ladder"),
                        alias("720p", "Rendition ladder"),
                        alias("480p", "Rendition ladder"),
                        alias("re-encode", "Transcoding"),
                    ]
                }
            }
            Section::AdminUsers => {
                const {
                    &[
                        option("Users"),
                        option("Role"),
                        option("Ban"),
                        option("Storage quota (GiB)"),
                        alias("user accounts", "Users"),
                        alias("roles", "Role"),
                        alias("moderation", "Ban"),
                    ]
                }
            }
            Section::AdminGames => {
                const {
                    &[
                        option("Games"),
                        option("Artwork"),
                        option("Cover"),
                        option("Logo"),
                        option("Icon"),
                        alias("custom games", "Games"),
                        alias("hero", "Artwork"),
                    ]
                }
            }
            Section::AdminWebhooks => {
                const {
                    &[
                        option("Clip announcements"),
                        option("Signing secret"),
                        option("discord"),
                        alias("announcements", "Clip announcements"),
                        alias("announce clips", "Clip announcements"),
                        alias("integrations", "Webhooks"),
                        alias("hmac", "Signing secret"),
                    ]
                }
            }
        }
    }

    /// Ports `searchSettingsCategories`: the sections whose label,
    /// description, or keywords contain `query`, either in the reader's
    /// language or in English. A match outside the label carries the keyword
    /// it matched as a hint.
    pub fn search(sections: &[Section], query: &str) -> Vec<(Section, Option<SharedString>)> {
        let query = normalize(query);
        if query.is_empty() {
            return sections.iter().map(|section| (*section, None)).collect();
        }
        let contains = |text: &str| normalize(text).contains(&query);
        sections
            .iter()
            .filter_map(|&section| {
                let english = section.english_label();
                let in_label = contains(&format!("{} {english}", section.label()));
                let description = section.description();
                let in_description = contains(&format!("{} {description}", t(description)));
                let keyword = section
                    .keywords()
                    .iter()
                    .find(|keyword| contains(&t(keyword.label)) || contains(keyword.english))
                    .map(|keyword| t(keyword.label));
                (in_label || in_description || keyword.is_some())
                    .then(|| (section, keyword.filter(|_| !in_label)))
            })
            .collect()
    }

    /// The panel view for this section.
    pub fn build_panel(self, window: &mut Window, cx: &mut App) -> AnyView {
        use super::{admin, desktop, user};
        match self {
            Section::Profile => cx
                .new(|cx| user::profile::ProfilePanel::new(window, cx))
                .into(),
            Section::Account => cx
                .new(|cx| user::account::AccountPanel::new(window, cx))
                .into(),
            Section::Appearance => cx
                .new(|cx| user::appearance::AppearancePanel::new(window, cx))
                .into(),
            Section::General => cx
                .new(|cx| user::general::GeneralPanel::new(window, cx))
                .into(),
            Section::Storage => cx
                .new(|cx| user::storage::StoragePanel::new(window, cx))
                .into(),
            Section::Desktop => cx
                .new(|cx| desktop::capture::DesktopCapturePanel::new(window, cx))
                .into(),
            Section::DesktopQuality => cx
                .new(|cx| desktop::quality::DesktopQualityPanel::new(window, cx))
                .into(),
            Section::DesktopAudio => cx
                .new(|cx| desktop::audio::DesktopAudioPanel::new(window, cx))
                .into(),
            Section::DesktopApp => cx
                .new(|cx| desktop::app::DesktopAppPanel::new(window, cx))
                .into(),
            Section::AdminBranding => cx
                .new(|cx| admin::branding::AdminBrandingPanel::new(window, cx))
                .into(),
            Section::AdminAuthentication => cx
                .new(|cx| admin::authentication::AdminAuthPanel::new(window, cx))
                .into(),
            Section::AdminUploadLimits => cx
                .new(|cx| admin::upload_limits::AdminUploadLimitsPanel::new(window, cx))
                .into(),
            Section::AdminTranscoding => cx
                .new(|cx| admin::transcoding::AdminTranscodingPanel::new(window, cx))
                .into(),
            Section::AdminUsers => cx
                .new(|cx| admin::users::AdminUsersPanel::new(window, cx))
                .into(),
            Section::AdminGames => cx
                .new(|cx| admin::games::AdminGamesPanel::new(window, cx))
                .into(),
            Section::AdminWebhooks => cx
                .new(|cx| admin::webhooks::AdminWebhooksPanel::new(window, cx))
                .into(),
        }
    }
}

/// `normalizeSearch`: case, German umlauts, and runs of whitespace fold
/// away, so "Schlüssel" matches "schluessel".
fn normalize(value: &str) -> String {
    let lower = value.trim().to_lowercase();
    let mut out = String::with_capacity(lower.len());
    let mut space = false;
    for c in lower.chars() {
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        match c {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            c => out.push(c),
        }
    }
    out
}
