//! "Add a theme" (`theme-import-dialog.tsx`): imports Alloy theme files,
//! dropped, chosen, or pasted as JSON, into the account. Names that clash
//! with an existing theme get a number. Files that don't parse are listed in
//! the dialog; a save the server refuses shows as a toast.

use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::{t, tf, tp};
use crate::settings::panel;
use crate::theme::custom::{self, CustomTheme, ThemeSource};
use crate::theme::{ActivePalette, AlloyTheme, sync};
use crate::ui::dialog::{self, ModalView};
use crate::ui::toast;
use crate::ui::{Button, RADIUS_LG, TextScale, icon};

const THEME_JSON_PLACEHOLDER: &str = r##"{
  "version": 2,
  "name": "Aurora",
  "variants": [
    { "appearance": "light",
      "colors": { "background": "#f7f8fb", "accent": "#0369a1" } },
    { "name": "Midnight", "appearance": "dark",
      "colors": { "background": "#10131a", "accent": "#7dd3fc" } }
  ]
}"##;

pub struct ThemeImportDialog {
    text: Entity<TextareaState>,
    adding: bool,
    errors: Vec<String>,
    _subscription: Subscription,
}

impl ThemeImportDialog {
    pub fn open(window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| Self::new(window, cx));
        dialog::open(view, window, cx);
    }

    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(THEME_JSON_PLACEHOLDER)
                .auto_grow(10, 24)
        });
        let subscription = cx.subscribe(&text, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            text,
            adding: false,
            errors: Vec::new(),
            _subscription: subscription,
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        dialog::close(cx.entity_id(), window, cx);
    }

    fn add_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value().to_string();
        if text.trim().is_empty() || self.adding {
            return;
        }
        self.import(vec![ThemeSource { text, name: None }], true, window, cx);
    }

    fn choose_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| this.add_files(paths, window, cx))
                .ok();
        })
        .detach();
    }

    fn add_files(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.is_empty() || self.adding {
            return;
        }
        let read = cx.background_executor().spawn(async move {
            paths
                .into_iter()
                .filter_map(|path| {
                    let text = std::fs::read(&path).ok()?;
                    Some(ThemeSource {
                        text: String::from_utf8_lossy(&text).into_owned(),
                        name: path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned()),
                    })
                })
                .collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let sources = read.await;
            this.update_in(cx, |this, window, cx| {
                this.import(sources, false, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Reads the sources and saves each theme in turn, stopping at the first
    /// the server refuses. The first one added is put to use.
    fn import(
        &mut self,
        sources: Vec<ThemeSource>,
        from_text: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if sources.is_empty() {
            return;
        }
        let (themes, errors) = custom::import_sources(&sources);
        if themes.is_empty() {
            self.errors = errors;
            cx.notify();
            return;
        }
        self.adding = true;
        self.errors.clear();
        cx.notify();
        let mut names: Vec<String> = cx
            .global::<AlloyTheme>()
            .custom
            .iter()
            .map(|theme| theme.name.clone())
            .collect();
        cx.spawn_in(window, async move |this, cx| {
            let mut added: Vec<String> = Vec::new();
            let mut failed = false;
            for draft in themes {
                let name = custom::unique_name(&draft.name, &names);
                let theme = CustomTheme {
                    id: custom::new_theme_id(),
                    name: name.clone(),
                    variants: draft.variants,
                    guided: false,
                };
                let Ok(task) = cx.update(|_, cx| sync::save_theme(theme, cx)) else {
                    return;
                };
                match task.await {
                    Ok(saved) => {
                        names.push(saved.name);
                        added.push(saved.id);
                    }
                    // The rest would most likely fail the same way, at the
                    // theme limit or while offline.
                    Err(error) => {
                        let message = panel::error_message(&error, "Couldn't save theme");
                        cx.update(|_, cx| {
                            toast::error(
                                tf("{file}: {error}", &[("file", &name), ("error", &message)]),
                                cx,
                            )
                        })
                        .ok();
                        failed = true;
                        break;
                    }
                }
            }
            this.update_in(cx, |this, window, cx| {
                this.adding = false;
                this.errors = errors;
                if let Some(first) = added.first() {
                    sync::select_family(first, cx);
                    toast::success(
                        tp(
                            added.len() as u64,
                            "Added {count} theme",
                            "Added {count} themes",
                            &[],
                        ),
                        cx,
                    );
                    if this.errors.is_empty() && !failed {
                        this.close(window, cx);
                        return;
                    }
                    if from_text {
                        this.text
                            .update(cx, |text, cx| text.set_value("", window, cx));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl ModalView for ThemeImportDialog {}

impl Render for ThemeImportDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let focused = self.text.read(cx).focus_handle(cx).is_focused(window);
        let empty = self.text.read(cx).value().trim().is_empty();
        let (accent, accent_soft) = (p.accent, p.accent_soft);
        let drop_zone = div()
            .id("theme-drop-zone")
            .flex()
            .items_center()
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_dashed()
            .border_color(p.border)
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style.border_color(accent).bg(accent_soft)
            })
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.add_files(paths.paths().to_vec(), window, cx)
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().fs_sm().medium().child(t("Theme files")))
                    .child(
                        div()
                            .fs_xs()
                            .text_color(p.foreground_dim)
                            .child(t("Drop Alloy theme .json files here.")),
                    ),
            )
            .child(
                Button::new("choose-theme-files")
                    .secondary()
                    .small()
                    .icon("file-up")
                    .label(t("Choose files"))
                    .disabled(self.adding)
                    .on_click(cx.listener(|this, _, window, cx| this.choose_files(window, cx))),
            );
        let (border, bg) = if focused {
            (p.accent_border, p.surface_raised)
        } else {
            (p.border, p.input)
        };
        let hover_border = p.border_strong;
        let hover_bg = p.surface_raised;
        let textarea = div()
            .min_h(px(192.))
            // The editor pads multi-line text by itself (11px across, 12px
            // down); this makes up the web's `px-3.5`.
            .px(px(3.))
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(border)
            .bg(bg)
            .font_family(crate::theme::FONT_MONO)
            .when(!focused, |this| {
                this.hover(move |style| style.border_color(hover_border).bg(hover_bg))
            })
            .when(focused, |this| {
                this.shadow(vec![BoxShadow {
                    color: p.accent_border.opacity(0.2),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(2.),
                    inset: true,
                }])
            })
            // The editor sizes its own text, so `text-xs` goes on it.
            .child(
                Textarea::new(&self.text)
                    .appearance(false)
                    .text_size(px(12.))
                    .line_height(px(16.)),
            );
        dialog::panel_secondary(576., cx)
            .child(dialog::header(
                t("Add a theme"),
                Some(t("Import Alloy theme files into your account.")),
                cx,
            ))
            .child(
                dialog::body()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(drop_zone)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(div().fs_sm().medium().child(t("Theme JSON")))
                            .child(textarea)
                            .child(div().fs_xs().text_color(p.foreground_dim).child(t(
                                "Colors you leave out are derived from the background and accent.",
                            ))),
                    )
                    .when(!self.errors.is_empty(), |this| {
                        this.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .fs_sm()
                                .text_color(p.danger)
                                .children(self.errors.iter().map(|error| {
                                    div()
                                        .flex()
                                        .items_start()
                                        .gap(px(8.))
                                        .child(
                                            icon("circle-alert")
                                                .size(px(16.))
                                                .mt(px(2.))
                                                .flex_none(),
                                        )
                                        .child(div().min_w_0().child(error.clone()))
                                })),
                        )
                    }),
            )
            .child(
                dialog::footer()
                    .child(
                        Button::new("theme-import-cancel")
                            .ghost()
                            .label(t("Cancel"))
                            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                    )
                    .child(
                        Button::new("theme-import-add")
                            .primary()
                            .icon("plus")
                            .label(t("Add theme"))
                            .disabled(empty || self.adding)
                            .on_click(cx.listener(|this, _, window, cx| this.add_text(window, cx))),
                    ),
            )
    }
}
