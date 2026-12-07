//! The settings modal (`settings-dialog.tsx`): the sidebar with the search
//! field, the grouped sections, the open panel's subsections, and the build
//! info; the title bar that turns into the save bar while edits are unsaved
//! (`settings-save-header.tsx`); and the panel's scroller.

use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::panel::Subsections;
use super::save::{Feedback, SettingsSave};
use super::sections::{Group, Section};
use crate::app::AppState;
use crate::components::feedback::{FeedbackLabels, FeedbackState, feedback_button};
use crate::i18n::{t, tf};
use crate::theme::ActivePalette;
use crate::ui::dialog::{self, ModalView};
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::text_field::TextField;
use crate::ui::{Button, RADIUS_MD, TextScale, icon, icon_sized};

/// The open dialog, so a second `open` switches its section instead.
struct OpenDialog(WeakEntity<SettingsDialog>);

impl Global for OpenDialog {}

/// A floating view the open panel shows over the dialog's bottom-right
/// corner, such as the theme editor.
struct Overlay(Option<AnyView>);

impl Global for Overlay {}

/// Shows `view` over the dialog's bottom-right corner, or clears it.
pub fn set_overlay(view: Option<AnyView>, cx: &mut App) {
    cx.set_global(Overlay(view));
    cx.refresh_windows();
}

pub fn open(section: Section, window: &mut Window, cx: &mut App) {
    if let Some(dialog) = cx
        .try_global::<OpenDialog>()
        .and_then(|open| open.0.upgrade())
    {
        dialog.update(cx, |dialog, cx| dialog.navigate(section, window, cx));
        return;
    }
    SettingsSave::clear(cx);
    Subsections::clear(cx);
    let dialog = cx.new(|cx| SettingsDialog::new(section, window, cx));
    cx.set_global(OpenDialog(dialog.downgrade()));
    dialog::open(dialog.clone(), window, cx);
    // The search field takes focus, as the web dialog's first control does.
    let search = dialog.read(cx).search.read(cx).focus_handle(cx);
    search.focus(window, cx);
}

/// Redraws the window in the current language, as the web reloads the page
/// after a language change: the open dialog relabels its search field and
/// rebuilds its panel.
pub fn relocalize(window: &mut Window, cx: &mut App) {
    if let Some(dialog) = cx
        .try_global::<OpenDialog>()
        .and_then(|open| open.0.upgrade())
    {
        dialog.update(cx, |dialog, cx| {
            dialog.search.update(cx, |search, cx| {
                search.set_placeholder(t("Search settings"), window, cx)
            });
            Subsections::clear(cx);
            dialog.panel = dialog.active.build_panel(window, cx);
            cx.notify();
        });
    }
    cx.refresh_windows();
}

/// The sections this user sees, in sidebar order (`useSettingsCategories`).
/// The native app always has the desktop runtime's bridge, so the Desktop
/// group always shows; its panels say when the runtime is unavailable.
fn visible_sections(cx: &App) -> Vec<Section> {
    let admin = AppState::is_admin(cx);
    Section::ALL
        .into_iter()
        .filter(|section| section.group() != Group::Admin || admin)
        .collect()
}

pub struct SettingsDialog {
    active: Section,
    panel: AnyView,
    search: Entity<InputState>,
    query: String,
    scroll: ScrollHandle,
    /// The last blocked close or switch the bar flashed for.
    seen_attention: u64,
    flashing: bool,
    _subscriptions: Vec<Subscription>,
}

impl SettingsDialog {
    fn new(section: Section, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sections = visible_sections(cx);
        let active = if sections.contains(&section) {
            section
        } else {
            sections[0]
        };
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search settings")));
        let subscription = cx.subscribe_in(&search, window, |this, state, event, _, cx| {
            if let InputEvent::Change = event {
                this.query = state.read(cx).value().to_string();
                cx.notify();
            }
        });
        cx.on_release(|_, cx| {
            if cx.has_global::<OpenDialog>() {
                cx.remove_global::<OpenDialog>();
            }
            SettingsSave::clear(cx);
            Subsections::clear(cx);
            cx.set_global(Overlay(None));
        })
        .detach();
        Self {
            active,
            panel: active.build_panel(window, cx),
            search,
            query: String::new(),
            scroll: ScrollHandle::new(),
            seen_attention: SettingsSave::attention(cx),
            flashing: false,
            _subscriptions: vec![subscription],
        }
    }

    /// Leaving a section drops its panel and any edits in it, so unsaved
    /// edits block it like closing does.
    fn navigate(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        if section == self.active || !visible_sections(cx).contains(&section) {
            return;
        }
        if SettingsSave::dirty(cx) {
            SettingsSave::request_attention(cx);
            return;
        }
        self.active = section;
        Subsections::clear(cx);
        set_overlay(None, cx);
        self.panel = section.build_panel(window, cx);
        // Sections share one scroller; a new one starts at its top.
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.request_dismiss(window, cx) {
            dialog::close(cx.entity_id(), window, cx);
        }
    }

    /// Replays the bar's flash after each blocked close or switch.
    fn track_attention(&mut self, cx: &mut Context<Self>) {
        let attention = SettingsSave::attention(cx);
        if attention == self.seen_attention {
            return;
        }
        self.seen_attention = attention;
        self.flashing = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(450))
                .await;
            this.update(cx, |this, cx| {
                if this.seen_attention == attention {
                    this.flashing = false;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn render_sidebar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let matches = Section::search(&visible_sections(cx), &self.query);
        let searching = !self.query.trim().is_empty();
        let groups: Vec<_> = Group::ALL
            .into_iter()
            .map(|group| {
                let items: Vec<_> = matches
                    .iter()
                    .filter(|(section, _)| section.group() == group)
                    .cloned()
                    .collect();
                (group, items)
            })
            .filter(|(_, items)| !items.is_empty())
            .collect();
        let empty = groups.is_empty();
        let nav = div()
            .id("settings-nav")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(4.))
            .overflow_y_scroll()
            .smooth_scroll(None)
            .child(
                div()
                    .px(px(10.))
                    .pb(px(12.))
                    .fs_lg()
                    .semibold()
                    .text_color(p.foreground)
                    .child(t("Settings")),
            )
            .child(
                div()
                    .mb(px(4.))
                    .child(TextField::new(&self.search).prefix(icon_sized(
                        "search",
                        14.,
                        p.foreground_dim,
                    ))),
            )
            .children(groups.into_iter().map(|(group, items)| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .when(group != Group::Account, |this| {
                        this.child(
                            div()
                                .px(px(10.))
                                .pt(px(20.))
                                .pb(px(6.))
                                .fs_xs()
                                .medium()
                                .text_color(p.foreground_faint)
                                .child(group.label()),
                        )
                    })
                    .children(items.into_iter().map(|(section, hint)| {
                        let active = section == self.active;
                        div()
                            .flex()
                            .flex_col()
                            .child(self.render_nav_item(section, hint, active, cx))
                            .when(active && !searching, |this| {
                                this.children(self.render_subsection_nav(window, cx))
                            })
                    }))
            }))
            .when(empty, |this| {
                this.child(
                    div()
                        .px(px(10.))
                        .pt(px(12.))
                        .fs_sm()
                        .text_color(p.foreground_faint)
                        .child(t("No settings found.")),
                )
            });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(256.))
            .h_full()
            .p(px(20.))
            .border_r_1()
            .border_color(p.border)
            .bg(p.background)
            .child(nav)
            // `SettingsBuildInfo`: the native app is one build, so only the
            // desktop line shows.
            .child(
                div()
                    .px(px(10.))
                    .pt(px(32.))
                    .fs_xs()
                    .line_height(px(19.5))
                    .text_color(p.foreground_dim)
                    .child(tf(
                        "Alloy Desktop {version}",
                        &[("version", &env!("CARGO_PKG_VERSION"))],
                    )),
            )
    }

    fn render_nav_item(
        &self,
        section: Section,
        hint: Option<SharedString>,
        active: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let hover_fg = p.foreground;
        let hover_bg = white().opacity(0.03);
        div()
            .id(SharedString::from(format!("settings-nav-{}", section.id())))
            .flex()
            .items_center()
            .gap(px(10.))
            .p(px(10.))
            .rounded(px(RADIUS_MD))
            .fs_sm()
            .cursor_pointer()
            .map(|this| {
                if active {
                    this.bg(p.surface_raised).text_color(p.foreground)
                } else {
                    this.text_color(p.foreground_dim)
                        .hover(move |style| style.text_color(hover_fg).bg(hover_bg))
                }
            })
            .child(icon(section.icon()).size(px(16.)).flex_none())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(div().truncate().child(section.label()))
                    .when_some(hint, |this, hint| {
                        this.child(
                            div()
                                .truncate()
                                .fs_xs()
                                .text_color(p.foreground_faint)
                                .child(hint),
                        )
                    }),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.navigate(section, window, cx)))
    }

    /// `SettingsSectionNav`: the open panel's subsections, worth listing
    /// only when there are two or more and the panel overflows by a quarter
    /// of its height. The one being read is highlighted.
    fn render_subsection_nav(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let p = cx.palette().clone();
        let entries = cx.try_global::<Subsections>()?.painted.clone();
        let viewport = self.scroll.bounds();
        let overflow = self.scroll.max_offset().y;
        if entries.len() < 2 || overflow <= viewport.size.height * 0.25 {
            return None;
        }
        let offset = self.scroll.offset().y;
        // The last heading above the top quarter of the scroller is the one
        // being read; at the bottom, the last section counts even if short.
        let at_bottom = -offset >= overflow - px(2.);
        let line = viewport.top() + viewport.size.height / 4.;
        let current = if at_bottom {
            entries.last().map(|entry| entry.label.clone())
        } else {
            entries
                .iter()
                .rev()
                .find(|entry| entry.top <= line)
                .or(entries.first())
                .map(|entry| entry.label.clone())
        };
        let _ = window;
        let hover_fg = p.foreground;
        let hover_border = p.foreground_muted;
        Some(
            div()
                .mt(px(4.))
                .ml(px(22.))
                .flex()
                .flex_col()
                .children(entries.into_iter().map(|entry| {
                    let selected = current.as_ref() == Some(&entry.label);
                    let top = entry.top;
                    div()
                        .id(SharedString::from(format!(
                            "settings-subnav-{}",
                            entry.label
                        )))
                        .truncate()
                        .border_l_2()
                        .py(px(8.))
                        .pl(px(12.))
                        .fs_sm()
                        .cursor_pointer()
                        .map(|this| {
                            if selected {
                                this.border_color(p.foreground).text_color(p.foreground)
                            } else {
                                this.border_color(p.border)
                                    .text_color(p.foreground_dim)
                                    .hover(move |style| {
                                        style.border_color(hover_border).text_color(hover_fg)
                                    })
                            }
                        })
                        .child(entry.label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            // Lands the heading 32px below the scroller's top
                            // (`scroll-mt-8`).
                            let viewport = this.scroll.bounds();
                            let offset = this.scroll.offset();
                            let max = this.scroll.max_offset().y;
                            let target =
                                (offset.y - (top - viewport.top() - px(32.))).clamp(-max, px(0.));
                            this.scroll.set_offset(point(offset.x, target));
                            cx.notify();
                        }))
                })),
        )
    }

    /// `SettingsSaveHeader`: the section title and close button, swapped for
    /// the unsaved-changes banner while a form is dirty or a save reports.
    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let dirty = SettingsSave::dirty(cx);
        let saving = SettingsSave::saving(cx);
        let valid = SettingsSave::valid(cx);
        let feedback = SettingsSave::feedback(cx);
        let visible = dirty || feedback != Feedback::Idle;
        let flashing = self.flashing;
        let hover_fg = p.foreground;
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(53.))
            .px(px(40.))
            .border_b_1()
            .map(|this| {
                if flashing {
                    this.border_color(p.danger).bg(p.danger).text_color(white())
                } else {
                    this.border_color(p.border).bg(p.background)
                }
            });
        if !visible {
            return header.child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .truncate()
                            .fs_xl()
                            .semibold()
                            .text_color(p.foreground)
                            .child(self.active.label()),
                    )
                    .child(
                        div()
                            .id("settings-close")
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(28.))
                            .rounded(px(RADIUS_MD))
                            .cursor_pointer()
                            .text_color(p.foreground_muted)
                            .hover(move |style| style.text_color(hover_fg))
                            .tooltip(|window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(t("Close settings"))
                                    .build(window, cx)
                            })
                            .child(icon("x").size(px(16.)))
                            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                    ),
            );
        }
        let message = match feedback {
            Feedback::Error => t("Couldn't save changes"),
            Feedback::Success => t("Changes saved."),
            _ => t("You have unsaved changes."),
        };
        let state = if saving {
            FeedbackState::Pending
        } else {
            match feedback {
                Feedback::Idle => FeedbackState::Idle,
                Feedback::Pending => FeedbackState::Pending,
                Feedback::Success => FeedbackState::Success,
                Feedback::Error => FeedbackState::Error,
            }
        };
        let attention = self.seen_attention;
        let banner = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_clamp(2)
                    .fs_sm()
                    .line_height(px(17.875))
                    .medium()
                    .when(!flashing, |this| this.text_color(p.foreground))
                    .child(message),
            )
            .child(
                Button::new("settings-discard")
                    .ghost()
                    .small()
                    .label(t("Cancel"))
                    .disabled(saving)
                    .on_click(|_, window, cx| SettingsSave::discard_all(window, cx)),
            )
            .child(feedback_button(
                Button::new("settings-save")
                    .primary()
                    .small()
                    .disabled(saving || !valid || state == FeedbackState::Success)
                    .on_click(|_, window, cx| SettingsSave::save_all(window, cx)),
                state,
                FeedbackLabels::new(t("Save"))
                    .icon("save")
                    .pending(t("Saving…"))
                    .success(t("Saved"))
                    .error(t("Try again")),
            ));
        header.child(if flashing {
            banner
                .relative()
                .with_animation(
                    ElementId::NamedInteger("settings-shake".into(), attention),
                    Animation::new(Duration::from_millis(450)),
                    |this, delta| this.left(px(shake_offset(delta))),
                )
                .into_any_element()
        } else {
            banner.into_any_element()
        })
    }
}

/// `alloy-attention-shake`: a decaying sideways shake.
fn shake_offset(delta: f32) -> f32 {
    const KEYS: [(f32, f32); 6] = [
        (0., 0.),
        (0.2, -6.),
        (0.4, 5.),
        (0.6, -3.),
        (0.8, 2.),
        (1., 0.),
    ];
    let index = KEYS
        .iter()
        .position(|(at, _)| *at >= delta)
        .unwrap_or(KEYS.len() - 1)
        .max(1);
    let (from_at, from) = KEYS[index - 1];
    let (to_at, to) = KEYS[index];
    let span = (to_at - from_at).max(f32::EPSILON);
    from + (to - from) * ((delta - from_at) / span).clamp(0., 1.)
}

impl ModalView for SettingsDialog {
    /// Escape, a backdrop click, and the close button are blocked while
    /// edits are unsaved; the save bar flashes to point at Save and Cancel.
    fn request_dismiss(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> bool {
        if SettingsSave::dirty(cx) {
            SettingsSave::request_attention(cx);
            return false;
        }
        true
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.track_attention(cx);
        let p = cx.palette().clone();
        // `h-[94vh] max-h-[1040px] w-[calc(100vw-2rem)] max-w-7xl`.
        let viewport = window.viewport_size();
        let width = (viewport.width - px(32.)).min(px(1280.));
        let height = (viewport.height * 0.94).min(px(1040.));
        let overlay = cx
            .try_global::<Overlay>()
            .and_then(|overlay| overlay.0.clone());
        let active = self.active;
        dialog::panel_secondary(1280., cx)
            .w(width)
            .h(height)
            .flex_row()
            .shadow(vec![BoxShadow {
                color: black().opacity(0.82),
                offset: point(px(0.), px(28.)),
                blur_radius: px(90.),
                spread_radius: px(-38.),
                inset: false,
            }])
            .child(self.render_sidebar(window, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(self.render_header(cx))
                    .child(
                        div()
                            .id("settings-panel")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .smooth_scroll(&self.scroll)
                            .child(div().px(px(40.)).py(px(32.)).child(
                                div().child(self.panel.clone()).with_animation(
                                    SharedString::from(format!("settings-fade-{}", active.id())),
                                    Animation::new(Duration::from_millis(180)),
                                    |this, delta| this.opacity(delta),
                                ),
                            )),
                    )
                    // Closes the frame's subsection list, after the panel
                    // recorded it, and redraws the sidebar when it moved.
                    .child(
                        canvas(
                            |_, window, cx| {
                                if Subsections::finish_frame(cx) {
                                    window.request_animation_frame();
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .size_0(),
                    ),
            )
            .when_some(overlay, |this, overlay| {
                this.child(
                    div()
                        .absolute()
                        .right(px(16.))
                        .bottom(px(16.))
                        .child(overlay),
                )
            })
            .text_color(p.foreground)
    }
}
