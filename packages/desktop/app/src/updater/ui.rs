//! The update pill in the rail (`DesktopUpdatePill`) and the updates row of
//! Settings › Desktop › App (`DesktopUpdateSettings`).

use std::f32::consts::{FRAC_PI_2, TAU};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Status, UpdateState};
use crate::i18n::{t, tf};
use crate::settings::panel::SettingRow;
use crate::theme::ActivePalette;
use crate::ui::dialog::ConfirmDialog;
use crate::ui::toast;
use crate::ui::{Button, RADIUS_MD, icon_sized};
use crate::windows;

/// Where a user reinstalls when an update fails its signature check.
const RELEASES_URL: &str = "https://github.com/zekurio/alloy/releases/latest";

/// "Update ready" in the rail's bottom cluster, ringed with the download's
/// progress while it downloads. An update that failed its signature check
/// turns it into a link to the releases page. Nothing shows until an update
/// is available.
pub fn update_pill(_cx: &mut App) -> impl IntoElement {
    UpdatePill
}

pub fn settings_section() -> AnyElement {
    UpdateSettings.into_any_element()
}

fn open_restart_dialog(window: &mut Window, cx: &mut App) {
    ConfirmDialog::open(
        t("Install the update and restart Alloy?"),
        t("Recording will stop while the desktop update is installed."),
        t("Install and restart"),
        false,
        |_, cx| {
            let restart = super::restart_to_install(cx);
            cx.spawn(async move |_| restart.await.map_err(|error| error.to_string()))
        },
        window,
        cx,
    );
}

/// The pill's own download request (its `useMutation`).
#[derive(Default)]
struct PillAction {
    pending: bool,
}

#[derive(IntoElement)]
struct UpdatePill;

impl RenderOnce for UpdatePill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let action =
            window.use_keyed_state("desktop-update-pill", cx, |_, _| PillAction::default());
        let state = super::state(cx);
        let status = state.status;
        if !matches!(
            status,
            Status::Available | Status::Downloading | Status::Downloaded
        ) {
            return Empty.into_any_element();
        }
        let p = cx.palette().clone();
        let (hover_bg, label_text) = (p.accent.opacity(0.2), p.accent);
        let item = div()
            .id("desktop-update")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(40.))
            .rounded(px(RADIUS_MD))
            .text_color(label_text)
            .bg(p.accent.opacity(0.12));

        if status == Status::Available && state.unverified {
            let message =
                t("The update couldn't be verified. Reinstall Alloy from the releases page.");
            return item
                .cursor_pointer()
                .hover(move |style| style.bg(hover_bg))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(message.clone()).build(window, cx)
                })
                // Opens in the user's browser, like every link off the server.
                .on_click(|_, _, _| windows::open_external(RELEASES_URL))
                .child(icon_sized("circle-alert", 24., p.danger))
                .into_any_element();
        }

        let downloaded = status == Status::Downloaded;
        // A started restart leaves the app quitting, so it stays pending.
        let pending = action.read(cx).pending || super::installing(cx);
        let busy = status == Status::Downloading || pending;
        let percent = state.download_percent();
        let label = pill_label(&state, pending, percent);
        item.when(busy, |this| this.opacity(0.8))
            .when(!busy, |this| {
                this.cursor_pointer().hover(move |style| style.bg(hover_bg))
            })
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            .on_click(move |_, window, cx| {
                if busy {
                    return;
                }
                if status == Status::Available {
                    start_download(&action, cx);
                } else if downloaded {
                    open_restart_dialog(window, cx);
                }
            })
            .when_some(percent, |this, percent| {
                this.child(progress_ring(percent, p.accent))
            })
            .child(if downloaded {
                icon_sized("refresh-cw", 24., p.accent)
            } else {
                icon_sized("download", 24., p.accent)
            })
            .into_any_element()
    }
}

fn pill_label(state: &UpdateState, pending: bool, percent: Option<u8>) -> SharedString {
    let downloaded = state.status == Status::Downloaded;
    if pending {
        if downloaded {
            t("Restarting…")
        } else {
            t("Starting download…")
        }
    } else if downloaded {
        t("Restart to update")
    } else if state.status == Status::Available {
        t("Update available")
    } else {
        match percent {
            Some(percent) => tf(
                "Downloading {progress}%",
                &[("progress", &percent.to_string())],
            ),
            None => t("Downloading update"),
        }
    }
}

/// A failure goes to a toast and the pill offers the download again; an
/// update that failed its signature check shows as the releases link instead.
fn start_download(action: &Entity<PillAction>, cx: &mut App) {
    action.update(cx, |action, cx| {
        action.pending = true;
        cx.notify();
    });
    let download = super::download(cx);
    let action = action.downgrade();
    cx.spawn(async move |cx| {
        let failed = download.await.is_err();
        action
            .update(cx, |action, cx| {
                action.pending = false;
                if failed && !super::state(cx).unverified {
                    toast::error(t("Couldn't download the update."), cx);
                }
                cx.notify();
            })
            .ok();
    })
    .detach();
}

/// A ring around the rail item that fills clockwise from the top as the
/// update downloads: a faint track and the downloaded arc.
fn progress_ring(percent: u8, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            // The web ring: r=18 with a 2px stroke in a 40px box.
            let scale = f32::from(bounds.size.width) / 40.;
            let center = bounds.center();
            if let Some(track) = arc_path(center, 18. * scale, 2. * scale, 1.) {
                window.paint_path(track, color.opacity(0.25));
            }
            let sweep = f32::from(percent.min(100)) / 100.;
            if sweep > 0.
                && let Some(arc) = arc_path(center, 18. * scale, 2. * scale, sweep)
            {
                window.paint_path(arc, color);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn arc_path(center: Point<Pixels>, radius: f32, width: f32, sweep: f32) -> Option<Path> {
    let steps = (72. * sweep).ceil().max(1.) as usize;
    let mut builder = PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: LineCap::Round,
        ..Default::default()
    }));
    for step in 0..=steps {
        let angle = -FRAC_PI_2 + TAU * sweep * step as f32 / steps as f32;
        let at = point(
            center.x + px(radius * angle.cos()),
            center.y + px(radius * angle.sin()),
        );
        if step == 0 {
            builder.move_to(at);
        } else {
            builder.line_to(at);
        }
    }
    builder.build().ok()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Checking,
    Downloading,
}

/// The row's own request and what it reported; failures go to a toast.
#[derive(Default)]
struct SettingsAction {
    phase: Option<Phase>,
    /// Shown on the check button after a check found nothing.
    success: Option<SharedString>,
}

#[derive(IntoElement)]
struct UpdateSettings;

impl RenderOnce for UpdateSettings {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let action = window.use_keyed_state("desktop-update-settings", cx, |_, _| {
            SettingsAction::default()
        });
        let state = super::state(cx);
        let installing = super::installing(cx);
        let (phase, success) = {
            let action = action.read(cx);
            (action.phase, action.success.clone())
        };
        let idle = phase.is_none() && !installing;
        let check_busy = phase == Some(Phase::Checking) || state.status == Status::Checking;
        let download_busy =
            phase == Some(Phase::Downloading) || state.status == Status::Downloading;
        let check_disabled =
            !state.supported || !idle || !matches!(state.status, Status::Idle | Status::Available);

        let control = match state.status {
            Status::Downloaded => Button::new("update-install")
                .small()
                .icon("refresh-ccw")
                .icon_size(14.)
                .label(if installing {
                    t("Installing...")
                } else {
                    t("Install and restart")
                })
                .loading(installing)
                .on_click(|_, window, cx| open_restart_dialog(window, cx)),
            Status::Available => {
                let action = action.clone();
                Button::new("update-download")
                    .small()
                    .icon("download")
                    .icon_size(14.)
                    .label(if download_busy {
                        t("Downloading...")
                    } else {
                        t("Download update")
                    })
                    .loading(download_busy)
                    .disabled(!idle)
                    .on_click(move |_, _, cx| run(&action, Phase::Downloading, cx))
            }
            _ => {
                let action = action.clone();
                let busy = check_busy || state.status == Status::Downloading;
                Button::new("update-check")
                    .small()
                    .secondary()
                    .icon("search")
                    .icon_size(14.)
                    .label(if check_busy {
                        t("Checking...")
                    } else if state.status == Status::Downloading {
                        t("Downloading...")
                    } else {
                        success.unwrap_or_else(|| t("Check for updates"))
                    })
                    .loading(busy)
                    .disabled(check_disabled)
                    .on_click(move |_, _, cx| run(&action, Phase::Checking, cx))
            }
        };
        SettingRow::new(t("Updates"))
            .description(if state.supported {
                t("Check for and install desktop app updates.")
            } else {
                t("Automatic updates are unavailable in this build.")
            })
            .control(control)
    }
}

fn run(action: &Entity<SettingsAction>, phase: Phase, cx: &mut App) {
    action.update(cx, |action, cx| {
        action.phase = Some(phase);
        action.success = None;
        cx.notify();
    });
    let task = match phase {
        Phase::Checking => super::check(cx),
        Phase::Downloading => super::download(cx),
    };
    let action = action.downgrade();
    cx.spawn(async move |cx| {
        let result = task.await;
        action
            .update(cx, |action, cx| {
                action.phase = None;
                match result {
                    Ok(state) => {
                        action.success = (phase == Phase::Checking && state.status == Status::Idle)
                            .then(|| t("No updates found."));
                    }
                    Err(error) => toast::error(error, cx),
                }
                cx.notify();
            })
            .ok();
    })
    .detach();
}
