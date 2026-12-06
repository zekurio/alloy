//! The display picker (`DisplayPickerDialog`): the display desktop capture
//! records, listed each time the picker opens.

use alloy_protocol::types::{RecordingCaptureMode, RecordingDisplay};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde::Deserialize;

use super::state;
use crate::desktop::Desktop;
use crate::i18n::t;
use crate::theme::ActivePalette;
use crate::ui::dialog::{self, ModalView};
use crate::ui::toast;
use crate::ui::{RADIUS_MD, RADIUS_SM, TextScale, icon_sized};

pub struct DisplayPicker {
    displays: Vec<RecordingDisplay>,
    loading: bool,
}

pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let mut picker = DisplayPicker {
            displays: Vec::new(),
            loading: true,
        };
        picker.load(window, cx);
        picker
    });
    dialog::open(view, window, cx);
}

impl DisplayPicker {
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let listing = Desktop::invoke("recording.listDisplays", Vec::new(), cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = listing.await;
            this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok(value) => this.displays = Vec::deserialize(&value).unwrap_or_default(),
                    Err(error) => {
                        toast::error(state::error_message(&error, "Couldn't load displays."), cx)
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Records `display`, turning capture on (`selectDisplay`).
    fn select(&mut self, display: &RecordingDisplay, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut settings) = state::snapshot(cx).settings {
            settings.enabled = true;
            settings.capture_mode = RecordingCaptureMode::Display;
            settings.selected_display_id = display.id.clone();
            state::save(settings, window, cx);
        }
        dialog::close(cx.entity_id(), window, cx);
    }

    /// `DisplayOption`.
    fn option(
        &self,
        index: usize,
        display: &RecordingDisplay,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = cx.palette().clone();
        let hover_border = p.border_strong;
        let picked = display.clone();
        div()
            .id(("display", index))
            .overflow_hidden()
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(p.border)
            .cursor_pointer()
            .hover(move |style| style.border_color(hover_border).bg(white().opacity(0.03)))
            .on_click(cx.listener(move |this, _, window, cx| this.select(&picked, window, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .aspect_ratio(16. / 9.)
                    .bg(black())
                    .child(icon_sized("monitor", 32., p.foreground_dim)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .child(
                        div()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .fs_sm()
                                    .semibold()
                                    .child(display.name.clone()),
                            )
                            .child(
                                div()
                                    .fs_xs()
                                    .text_color(p.foreground_dim)
                                    .child(format!("{} x{}", display.width, display.height)),
                            ),
                    )
                    .when(display.primary, |this| {
                        this.child(
                            div()
                                .flex_none()
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(RADIUS_SM))
                                .bg(p.accent.opacity(0.1))
                                .text_color(p.accent)
                                .text_size(px(10.))
                                .line_height(px(14.))
                                .semibold()
                                .child(t("Primary").to_uppercase()),
                        )
                    }),
            )
    }
}

impl ModalView for DisplayPicker {}

impl Render for DisplayPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let body = if self.loading {
            div()
                .flex()
                .h(px(160.))
                .items_center()
                .justify_center()
                .fs_sm()
                .text_color(p.foreground_muted)
                .child(t("Loading displays"))
        } else {
            let options: Vec<_> = self
                .displays
                .iter()
                .enumerate()
                .map(|(index, display)| self.option(index, display, cx).into_any_element())
                .collect();
            div().grid().grid_cols(2).gap(px(12.)).children(options)
        };
        dialog::panel_secondary(672., cx)
            .child(
                dialog::header(
                    t("Choose Display"),
                    Some(t(
                        "Select the display Alloy should use for desktop capture.",
                    )),
                    cx,
                )
                .pt(px(16.)),
            )
            .child(dialog::body().child(body))
    }
}
