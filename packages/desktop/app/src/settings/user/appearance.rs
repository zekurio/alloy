//! Settings › Appearance (`theme-settings.tsx`): the color scheme (system,
//! light, or dark) with its account sync, then every bundled, account, and
//! local theme as a card whose swatches pick light and dark separately. The
//! account's themes open in the floating editor (`theme_editor`) and come in
//! through the import dialog (`theme_import`); local themes, read from the
//! themes folder, can be duplicated or revealed there but not edited.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::theme_editor::{EditorSeed, ThemeEditor};
use super::theme_import::ThemeImportDialog;
use crate::i18n::{t, tf, tp};
use crate::settings::panel;
use crate::theme::custom::{self, CustomTheme, CustomVariant, THEME_VARIANT_NAME_MAX_LENGTH};
use crate::theme::{
    ActivePalette, AlloyTheme, Appearance, DEFAULT_DARK, DEFAULT_LIGHT, ThemeColors, ThemeFamily,
    ThemeMode, ThemeVariant, sync,
};
use crate::ui::controls::{Switch, setting_rows};
use crate::ui::dialog::ConfirmDialog;
use crate::ui::menu::{Menu, MenuEntry, Popup};
use crate::ui::{Button, ButtonSize, RADIUS_LG, TextScale, icon};

/// What a theme card's menu item does to the panel.
type MenuAction<V> = dyn Fn(&mut V, &mut Window, &mut Context<V>);

const MODES: [ThemeMode; 3] = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark];
/// A card's `rounded-xl` (Alloy caps it at `radius-lg`) inside its 1px
/// border.
const CARD_INNER_RADIUS: f32 = RADIUS_LG - 1.;

pub struct AppearancePanel {
    /// The card whose actions menu is open.
    menu_for: Option<String>,
    menu: Popup,
}

impl AppearancePanel {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            menu_for: None,
            menu: Popup::default(),
        }
    }

    fn open_editor(&mut self, seed: EditorSeed, window: &mut Window, cx: &mut Context<Self>) {
        let editor = cx.new(|cx| ThemeEditor::new(seed, window, cx));
        crate::settings::set_overlay(Some(editor.into()), cx);
    }

    fn confirm_delete(&mut self, theme: CustomTheme, window: &mut Window, cx: &mut Context<Self>) {
        let id = theme.id.clone();
        ConfirmDialog::open_with_pending(
            t("Delete theme?"),
            tf(
                "{theme} will be deleted from your account. Modes that use it go back to Alloy.",
                &[("theme", &theme.name)],
            ),
            t("Delete theme"),
            Some(t("Deleting…")),
            true,
            move |_, cx| {
                let task = sync::delete_theme(id.clone(), cx);
                cx.spawn(async move |_| {
                    task.await.map_err(|error| {
                        panel::error_message(&error, "Couldn't delete theme").to_string()
                    })
                })
            },
            window,
            cx,
        );
    }

    /// Saves the theme file where the user picks (`exportTheme`).
    fn export(&mut self, theme: CustomTheme, cx: &mut Context<Self>) {
        let directory = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let target =
            cx.prompt_for_new_path(&directory, Some(&custom::export_file_name(&theme.name)));
        let text = custom::serialize_file(&theme.name, &theme.variants);
        cx.background_executor()
            .spawn(async move {
                match target.await {
                    Ok(Ok(Some(path))) => {
                        if let Err(error) = std::fs::write(&path, text) {
                            log::warn!("Could not export the theme: {error}");
                        }
                    }
                    Ok(Err(error)) => log::warn!("Could not open the save dialog: {error:#}"),
                    _ => {}
                }
            })
            .detach();
    }

    fn render_color_scheme(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<AlloyTheme>();
        let light = theme.variant_colors(&theme.chosen(Appearance::Light));
        let dark = theme.variant_colors(&theme.chosen(Appearance::Dark));
        let current = theme.preferences.mode;
        let syncing = theme.preferences.sync;
        let p = cx.palette().clone();
        let cards = MODES.map(|mode| {
            let selected = current == mode;
            let miniature = match mode {
                ThemeMode::System => miniature(light.clone(), Some(dark.clone())),
                ThemeMode::Light => miniature(light.clone(), None),
                ThemeMode::Dark => miniature(dark.clone(), None),
            };
            let label = match mode {
                ThemeMode::System => t("System"),
                ThemeMode::Light => t("Light"),
                ThemeMode::Dark => t("Dark"),
            };
            let hover_border = p.border_strong;
            div()
                .id(SharedString::from(format!("color-scheme-{label}")))
                .flex()
                .flex_1()
                .min_w_0()
                .flex_col()
                .gap(px(8.))
                .p(px(8.))
                .rounded(px(RADIUS_LG))
                .border_1()
                .fs_sm()
                .medium()
                .cursor_pointer()
                .map(|this| {
                    if selected {
                        this.border_color(p.accent)
                            .bg(p.accent_soft)
                            .text_color(p.foreground)
                    } else {
                        this.border_color(p.border)
                            .bg(p.surface)
                            .text_color(p.foreground_muted)
                            .hover(move |style| style.border_color(hover_border))
                    }
                })
                .on_click(move |_, _, cx| sync::set_mode(mode, cx))
                .child(miniature)
                .child(div().flex().justify_center().truncate().child(label))
        });
        panel::subsection(t("Color scheme"), None, None, cx)
            .child(div().flex().gap(px(12.)).children(cards))
            .child(setting_rows(
                [panel::setting_row(t("Sync across devices"))
                    .description(t(
                        "Use the same color scheme and themes everywhere you sign in.",
                    ))
                    .control(panel::inline_switch(
                        Switch::new("theme-sync", syncing)
                            .on_change(|checked, _, cx| sync::set_sync(checked, cx)),
                    ))
                    .into_any_element()],
                cx,
            ))
    }

    fn render_themes(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let actions = div()
            .flex()
            .gap(px(8.))
            .child(
                Button::new("create-theme")
                    .secondary()
                    .icon("palette")
                    .label(t("Create theme"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        let seed = create_seed(cx);
                        this.open_editor(seed, window, cx);
                    })),
            )
            .child(
                Button::new("add-theme")
                    .secondary()
                    .icon("plus")
                    .label(t("Add theme"))
                    .on_click(|_, window, cx| ThemeImportDialog::open(window, cx)),
            )
            .child(
                Button::new("open-themes-folder")
                    .secondary()
                    .icon("folder-open")
                    .label(t("Open themes folder"))
                    .tooltip(t(
                        "Theme files in this folder show up here and update when you save them.",
                    ))
                    .on_click(|_, _, cx| crate::theme::local::open_folder(cx)),
            );
        let theme = cx.global::<AlloyTheme>();
        let families = theme.families.clone();
        let local_errors = theme.local_errors.clone();
        let cards: Vec<AnyElement> = families
            .iter()
            .map(|family| self.render_card(family, cx).into_any_element())
            .collect();
        // `sm:grid-cols-2 xl:grid-cols-3`, by the window's width.
        let viewport = window.viewport_size().width;
        let columns = if viewport >= px(1280.) {
            3
        } else if viewport >= px(640.) {
            2
        } else {
            1
        };
        let mut rows = Vec::new();
        let mut cards = cards.into_iter().peekable();
        while cards.peek().is_some() {
            let mut row = div().flex().gap(px(12.));
            for _ in 0..columns {
                row = row.child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .when_some(cards.next(), |this, card| this.child(card)),
                );
            }
            rows.push(row);
        }
        panel::subsection(
            t("Themes"),
            panel::text(t(
                "Pick a theme for both modes, or one of its swatches for just light or dark.",
            )),
            Some(actions.into_any_element()),
            cx,
        )
        .child(div().flex().flex_col().gap(px(12.)).children(rows))
        .when(!local_errors.is_empty(), |this| {
            let p = cx.palette();
            this.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .fs_sm()
                            .medium()
                            .text_color(p.foreground)
                            .child(t("Some theme files couldn't be loaded.")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .fs_sm()
                            .text_color(p.danger)
                            .children(local_errors.iter().map(|error| {
                                div()
                                    .flex()
                                    .items_start()
                                    .gap(px(8.))
                                    .child(
                                        icon("circle-alert").size(px(16.)).mt(px(2.)).flex_none(),
                                    )
                                    .child(div().min_w_0().child(error.clone()))
                            })),
                    ),
            )
        })
    }

    fn render_card(&self, family: &ThemeFamily, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let theme = cx.global::<AlloyTheme>();
        let shown_id = theme.chosen(theme.chosen_appearance()).id;
        let used: Vec<(Appearance, ThemeVariant)> = [Appearance::Light, Appearance::Dark]
            .into_iter()
            .filter_map(|appearance| {
                let chosen = theme.chosen(appearance);
                family
                    .variants
                    .iter()
                    .any(|variant| variant.id == chosen.id && variant.appearance == appearance)
                    .then_some((appearance, chosen))
            })
            .collect();
        let custom = family
            .custom
            .then(|| {
                theme
                    .custom
                    .iter()
                    .find(|entry| entry.id == family.id)
                    .cloned()
            })
            .flatten();
        let local_path = family
            .local
            .then(|| {
                theme
                    .local_theme(&family.id)
                    .map(|entry| entry.path.clone())
            })
            .flatten();
        let file_name = local_path
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned());
        let count = family.variants.len();
        let swatches: Vec<AnyElement> = family
            .variants
            .iter()
            .enumerate()
            .map(|(index, variant)| {
                let chosen = theme.chosen(variant.appearance);
                let slot = (chosen.id == variant.id).then_some(variant.appearance);
                // The card's rounded top corners clip the outer swatches.
                let corners = (
                    if index == 0 { CARD_INNER_RADIUS } else { 0. },
                    if index + 1 == count {
                        CARD_INNER_RADIUS
                    } else {
                        0.
                    },
                );
                swatch(
                    swatch_label(family, variant),
                    theme.variant_colors(variant),
                    slot,
                    shown_id == variant.id,
                    variant.id.clone(),
                    corners,
                    &p,
                )
                .into_any_element()
            })
            .collect();
        let detail: AnyElement = if used.is_empty() {
            div()
                .child(tp(
                    family.variants.len() as u64,
                    "{count} variant",
                    "{count} variants",
                    &[],
                ))
                .into_any_element()
        } else {
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(10.))
                .children(used.iter().map(|(appearance, variant)| {
                    div()
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(4.))
                        .child(
                            icon(match appearance {
                                Appearance::Light => "sun",
                                Appearance::Dark => "moon",
                            })
                            .size(px(12.))
                            .flex_none(),
                        )
                        .child(div().truncate().child(variant_short_name(family, variant)))
                }))
                .into_any_element()
        };
        let family_id = family.id.clone();
        let action = match (custom, local_path) {
            (Some(custom), _) => {
                let this = cx.entity().downgrade();
                let menu_family = family.clone();
                let entries = move || {
                    let (edit_theme, export_theme, delete_theme) =
                        (custom.clone(), custom.clone(), custom);
                    let family_for_edit = menu_family.clone();
                    let family_for_duplicate = menu_family.clone();
                    let family_id = menu_family.id;
                    vec![
                        Self::card_menu_item(
                            this.clone(),
                            &family_id,
                            "edit",
                            "pencil",
                            t("Edit theme"),
                            Box::new(move |panel, window, cx| {
                                let seed = edit_seed(&family_for_edit, &edit_theme, cx);
                                panel.open_editor(seed, window, cx);
                            }),
                        ),
                        Self::card_menu_item(
                            this.clone(),
                            &family_id,
                            "duplicate",
                            "copy",
                            t("Duplicate"),
                            Box::new(move |panel, window, cx| {
                                let seed = duplicate_seed(&family_for_duplicate, cx);
                                panel.open_editor(seed, window, cx);
                            }),
                        ),
                        Self::card_menu_item(
                            this.clone(),
                            &family_id,
                            "export",
                            "download",
                            t("Export"),
                            Box::new(move |panel, _, cx| panel.export(export_theme.clone(), cx)),
                        ),
                        MenuEntry::Separator,
                        Self::card_menu_item(
                            this,
                            &family_id,
                            "delete",
                            "trash",
                            t("Delete theme"),
                            Box::new(move |panel, window, cx| {
                                panel.confirm_delete(delete_theme.clone(), window, cx)
                            }),
                        )
                        .destructive(),
                    ]
                };
                self.render_card_menu(family, entries, cx)
                    .into_any_element()
            }
            (None, Some(path)) => {
                let this = cx.entity().downgrade();
                let menu_family = family.clone();
                let entries = move || {
                    let family_id = menu_family.id.clone();
                    let family_for_duplicate = menu_family;
                    vec![
                        Self::card_menu_item(
                            this.clone(),
                            &family_id,
                            "duplicate",
                            "copy",
                            t("Duplicate"),
                            Box::new(move |panel, window, cx| {
                                let seed = duplicate_seed(&family_for_duplicate, cx);
                                panel.open_editor(seed, window, cx);
                            }),
                        ),
                        Self::card_menu_item(
                            this,
                            &family_id,
                            "reveal",
                            "folder-open",
                            t("Reveal in folder"),
                            Box::new(move |_, _, cx| cx.reveal_path(&path)),
                        ),
                    ]
                };
                self.render_card_menu(family, entries, cx)
                    .into_any_element()
            }
            (None, None) => {
                let family = family.clone();
                Button::new(SharedString::from(format!("duplicate-{}", family.id)))
                    .ghost()
                    .size(ButtonSize::IconSm)
                    .icon("copy")
                    .icon_size(14.)
                    .tooltip(t("Duplicate"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        let seed = duplicate_seed(&family, cx);
                        this.open_editor(seed, window, cx);
                    }))
                    .into_any_element()
            }
        };
        let hover_border = p.border_strong;
        div()
            .id(SharedString::from(format!("theme-card-{}", family.id)))
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .flex_col()
            .overflow_hidden()
            .rounded(px(RADIUS_LG))
            .border_1()
            .bg(p.surface)
            .cursor_pointer()
            .map(|this| {
                if used.is_empty() {
                    this.border_color(p.border)
                        .hover(move |style| style.border_color(hover_border))
                } else {
                    this.border_color(p.accent_border)
                }
            })
            .on_click(move |_, _, cx| sync::select_family(&family_id, cx))
            .child(
                div()
                    .flex()
                    .h(px(64.))
                    .rounded_t(px(CARD_INNER_RADIUS))
                    .gap(px(1.))
                    .bg(p.border)
                    .border_b_1()
                    .border_color(p.border)
                    .children(swatches),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(10.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .fs_sm()
                                            .medium()
                                            .text_color(p.foreground)
                                            .child(family.label.clone()),
                                    )
                                    .when_some(file_name, |this, file_name| {
                                        this.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "local-theme-{}",
                                                    family.id
                                                )))
                                                .flex_none()
                                                .tooltip(move |window, cx| {
                                                    gpui_kit::component::tooltip::Tooltip::new(tf(
                                                        "Local theme file: {file}",
                                                        &[("file", &file_name)],
                                                    ))
                                                    .build(window, cx)
                                                })
                                                .child(
                                                    icon("folder")
                                                        .size(px(12.))
                                                        .flex_none()
                                                        .text_color(p.foreground_dim),
                                                ),
                                        )
                                    }),
                            )
                            .child(div().fs_xs().text_color(p.foreground_dim).child(detail)),
                    )
                    .child(div().flex_none().child(action)),
            )
    }

    /// One action in a theme card's menu, run against the panel.
    fn card_menu_item(
        this: WeakEntity<Self>,
        family_id: &str,
        key: &str,
        glyph: &str,
        label: SharedString,
        run: Box<MenuAction<Self>>,
    ) -> MenuEntry {
        MenuEntry::item(
            SharedString::from(format!("{key}-{family_id}")),
            label,
            move |window, cx| {
                this.update(cx, |panel, cx| run(panel, window, cx)).ok();
            },
        )
        .icon(SharedString::from(glyph.to_owned()))
    }

    /// The card's `ellipsis` button and the menu it opens, whose `entries`
    /// are only built while it's open.
    fn render_card_menu(
        &self,
        family: &ThemeFamily,
        entries: impl FnOnce() -> Vec<MenuEntry>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open = self.menu.is_open() && self.menu_for.as_deref() == Some(family.id.as_str());
        let id = family.id.clone();
        let dismiss = cx.entity().downgrade();
        div()
            .relative()
            .child(
                Button::new(SharedString::from(format!("theme-actions-{}", family.id)))
                    .ghost()
                    .size(ButtonSize::IconSm)
                    .icon("ellipsis")
                    .icon_size(14.)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if this.menu_for.as_deref() != Some(id.as_str()) {
                            this.menu = Popup::default();
                            this.menu_for = Some(id.clone());
                        }
                        this.menu.toggle();
                        cx.notify();
                    })),
            )
            .when(open, |this| {
                this.child(
                    Menu::new("theme-actions-menu", move |_, cx| {
                        dismiss
                            .update(cx, |panel, cx| {
                                panel.menu.dismiss();
                                cx.notify();
                            })
                            .ok();
                    })
                    .offset(6.)
                    .entries(entries()),
                )
            })
    }
}

impl Render for AppearancePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        panel::sections()
            .child(self.render_color_scheme(cx))
            .child(self.render_themes(window, cx))
    }
}

/// The app in `colors`: a rail with its active item, a header, and clips
/// (`AppMiniature`). With `right`, the right half shows that palette, as
/// System splits light and dark down the middle.
fn miniature(left: ThemeColors, right: Option<ThemeColors>) -> impl IntoElement {
    div().w_full().aspect_ratio(16. / 10.).child(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| match &right {
                None => paint_miniature(bounds, &left, window),
                Some(right) => {
                    // Light stops just past the middle, so its border doesn't
                    // show through the dark half's edges.
                    let middle = bounds.size.width / 2.;
                    let left_half =
                        Bounds::new(bounds.origin, size(middle + px(1.), bounds.size.height));
                    window.with_content_mask(Some(ContentMask { bounds: left_half }), |window| {
                        paint_miniature(bounds, &left, window)
                    });
                    let right_half = Bounds::new(
                        point(bounds.origin.x + middle, bounds.origin.y),
                        size(bounds.size.width - middle, bounds.size.height),
                    );
                    window.with_content_mask(Some(ContentMask { bounds: right_half }), |window| {
                        paint_miniature(bounds, right, window)
                    });
                }
            },
        )
        .size_full(),
    )
}

fn color_of(value: &str) -> Hsla {
    crate::theme::color::color_or(value, "#808080").hsla()
}

fn rect(x: Pixels, y: Pixels, w: Pixels, h: Pixels) -> Bounds<Pixels> {
    Bounds::new(point(x, y), size(w.max(px(0.)), h.max(px(0.))))
}

fn paint_miniature(bounds: Bounds<Pixels>, colors: &ThemeColors, window: &mut Window) {
    let border = color_of(&colors.border);
    window.paint_quad(quad(
        bounds,
        px(8.),
        color_of(&colors.background),
        px(1.),
        border,
        BorderStyle::Solid,
    ));
    let inner = rect(
        bounds.origin.x + px(1.),
        bounds.origin.y + px(1.),
        bounds.size.width - px(2.),
        bounds.size.height - px(2.),
    );
    let (x, y, w, h) = (
        inner.origin.x,
        inner.origin.y,
        inner.size.width,
        inner.size.height,
    );

    // The rail: 12% wide, its items half its width, 5% down.
    let rail_w = w * 0.12;
    window.paint_quad(quad(
        rect(x, y, rail_w, h),
        Corners {
            top_left: px(7.),
            bottom_left: px(7.),
            ..Default::default()
        },
        color_of(&colors.surface),
        Edges {
            right: px(1.),
            ..Default::default()
        },
        border,
        BorderStyle::Solid,
    ));
    let item = (rail_w - px(1.)) * 0.5;
    let item_x = x + (rail_w - px(1.) - item) / 2.;
    for (index, color) in [&colors.accent, &colors.border_strong, &colors.border_strong]
        .into_iter()
        .enumerate()
    {
        let item_y = y + w * 0.05 + (item + px(4.)) * index as f32;
        window.paint_quad(
            fill(rect(item_x, item_y, item, item), color_of(color)).corner_radii(px(2.)),
        );
    }

    // The header: 16% high, beside the rail.
    let left = x + rail_w;
    let content_w = w - rail_w;
    let header_h = h * 0.16;
    window.paint_quad(quad(
        rect(left, y, content_w, header_h),
        px(0.),
        transparent_black(),
        Edges {
            bottom: px(1.),
            ..Default::default()
        },
        border,
        BorderStyle::Solid,
    ));
    let pad = w * 0.05;
    let inner_w = content_w - pad * 2.;
    let inner_h = header_h - px(1.);
    let gap = inner_w * 0.06;
    let title_w = inner_w * 0.14;
    let button_w = inner_w * 0.16;
    let search_w = inner_w - title_w - button_w - gap * 2.;
    let mid = y + inner_h / 2.;
    let pill = |px_x: Pixels, width: Pixels, height: Pixels, color: &str, window: &mut Window| {
        window.paint_quad(
            fill(
                rect(px_x, mid - height / 2., width, height),
                color_of(color),
            )
            .corner_radii(height / 2.),
        );
    };
    let start = left + pad;
    pill(start, title_w, inner_h * 0.18, &colors.text_muted, window);
    pill(
        start + title_w + gap,
        search_w,
        inner_h * 0.45,
        &colors.input,
        window,
    );
    pill(
        start + title_w + gap + search_w + gap,
        button_w,
        inner_h * 0.45,
        &colors.accent,
        window,
    );

    // Clips: three columns of thumbnails with a title line under each.
    let grid_w = content_w - pad * 2.;
    let gap_x = grid_w * 0.05;
    let column = (grid_w - gap_x * 2.) / 3.;
    let thumb_h = column * (9. / 16.);
    let row_h = thumb_h + px(4.) + px(3.);
    for index in 0..6 {
        let col = (index % 3) as f32;
        let row = (index / 3) as f32;
        let cell_x = left + pad + (column + gap_x) * col;
        let cell_y = y + header_h + pad + (row_h + px(6.)) * row;
        window.paint_quad(
            fill(
                rect(cell_x, cell_y, column, thumb_h),
                color_of(&colors.surface_raised),
            )
            .corner_radii(px(2.)),
        );
        window.paint_quad(
            fill(
                rect(cell_x, cell_y + thumb_h + px(4.), column * 0.75, px(3.)),
                color_of(&colors.text_dim),
            )
            .corner_radii(px(1.5)),
        );
    }
}

/// One variant as diagonal bands of its key colors, with its status colors
/// as dots in the corner (`ThemeSwatch`). The chip marks the mode it's used
/// for, filled with the accent while it's the one on screen.
fn swatch(
    label: String,
    colors: ThemeColors,
    slot: Option<Appearance>,
    shown: bool,
    variant_id: String,
    (top_left, top_right): (f32, f32),
    p: &crate::theme::Palette,
) -> impl IntoElement {
    let usage = slot.map(|slot| match slot {
        Appearance::Light => t("Used in light mode"),
        Appearance::Dark => t("Used in dark mode"),
    });
    let description: SharedString = match usage {
        Some(usage) => format!("{label} · {usage}").into(),
        None => label.into(),
    };
    let ring = p.foreground.opacity(0.4);
    let background = color_of(&colors.background);
    let dots = [&colors.success, &colors.warning, &colors.danger].map(|color| {
        div()
            .size(px(7.))
            .rounded_full()
            .bg(color_of(color))
            .shadow(vec![BoxShadow {
                color: background,
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(1.),
                inset: false,
            }])
    });
    let (chip_bg, chip_fg) = if shown {
        (p.accent, p.accent_foreground)
    } else {
        (p.background, p.foreground)
    };
    let bands = [
        (color_of(&colors.background), 0.),
        (color_of(&colors.accent), 0.5),
        (color_of(&colors.text), 0.75),
    ];
    div()
        .id(SharedString::from(format!("swatch-{variant_id}")))
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(description.clone()).build(window, cx)
        })
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            sync::select_variant(&variant_id, cx);
        })
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    paint_stripes(bounds, &bands, (top_left, top_right), window)
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded_tl(px(top_left))
                .rounded_tr(px(top_right))
                .hover(move |style| {
                    style.shadow(vec![BoxShadow {
                        color: ring,
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(2.),
                        inset: true,
                    }])
                }),
        )
        .child(
            div()
                .absolute()
                .top(px(6.))
                .right(px(6.))
                .flex()
                .gap(px(3.))
                .children(dots),
        )
        .when_some(slot, |this, slot| {
            this.child(
                div()
                    .absolute()
                    .bottom(px(6.))
                    .left(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(20.))
                    .rounded_full()
                    .bg(chip_bg)
                    .text_color(chip_fg)
                    .shadow(vec![BoxShadow {
                        color: black().opacity(0.05),
                        offset: point(px(0.), px(1.)),
                        blur_radius: px(2.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .child(
                        icon(match slot {
                            Appearance::Light => "sun",
                            Appearance::Dark => "moon",
                        })
                        .size(px(12.)),
                    ),
            )
        })
}

/// Background, accent, and text as bands along a 135° gradient: each band
/// starts where `x + y` reaches its share of `width + height`.
fn paint_stripes(
    bounds: Bounds<Pixels>,
    bands: &[(Hsla, f32); 3],
    (top_left, top_right): (f32, f32),
    window: &mut Window,
) {
    let (w, h) = (bounds.size.width / px(1.), bounds.size.height / px(1.));
    let total = w + h;
    let outline = rounded_top_rect(w, h, top_left, top_right);
    for (color, from) in bands {
        let polygon = clip_half_plane(&outline, total * from);
        if polygon.len() < 3 {
            continue;
        }
        let mut path = PathBuilder::fill();
        for (index, (x, y)) in polygon.iter().enumerate() {
            let at = point(bounds.origin.x + px(*x), bounds.origin.y + px(*y));
            if index == 0 {
                path.move_to(at);
            } else {
                path.line_to(at);
            }
        }
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, *color);
        }
    }
}

/// A `w`×`h` rectangle whose top corners are rounded, as a polygon.
fn rounded_top_rect(w: f32, h: f32, top_left: f32, top_right: f32) -> Vec<(f32, f32)> {
    const STEPS: usize = 8;
    let arc = |cx: f32, cy: f32, radius: f32, from: f32| {
        (0..=STEPS).map(move |step| {
            let angle = (from + 90. * step as f32 / STEPS as f32).to_radians();
            (cx + radius * angle.cos(), cy + radius * angle.sin())
        })
    };
    let mut points = Vec::new();
    if top_left > 0. {
        points.extend(arc(top_left, top_left, top_left, 180.));
    } else {
        points.push((0., 0.));
    }
    if top_right > 0. {
        points.extend(arc(w - top_right, top_right, top_right, 270.));
    } else {
        points.push((w, 0.));
    }
    points.push((w, h));
    points.push((0., h));
    points
}

/// The part of the polygon where `x + y >= threshold`.
fn clip_half_plane(polygon: &[(f32, f32)], threshold: f32) -> Vec<(f32, f32)> {
    let inside = |(x, y): (f32, f32)| x + y >= threshold;
    let mut out = Vec::new();
    for index in 0..polygon.len() {
        let current = polygon[index];
        let next = polygon[(index + 1) % polygon.len()];
        if inside(current) {
            out.push(current);
        }
        if inside(current) != inside(next) {
            let (a, b) = (current.0 + current.1, next.0 + next.1);
            let ratio = (threshold - a) / (b - a);
            out.push((
                current.0 + (next.0 - current.0) * ratio,
                current.1 + (next.1 - current.1) * ratio,
            ));
        }
    }
    out
}

fn is_alloy_variant(id: &str) -> bool {
    id == DEFAULT_LIGHT || id == DEFAULT_DARK
}

/// Alloy's variant names are translated; palette and custom names are not.
fn variant_name(variant: &ThemeVariant) -> String {
    if is_alloy_variant(&variant.id) {
        t(&variant.label).to_string()
    } else {
        variant.label.clone()
    }
}

/// The variant's name inside its theme's card: "Catppuccin Mocha" reads as
/// "Mocha".
fn variant_short_name(family: &ThemeFamily, variant: &ThemeVariant) -> String {
    if family.custom || family.local {
        return variant.label.clone();
    }
    let name = variant_name(variant);
    match name.strip_prefix(&format!("{} ", family.label)) {
        Some(short) => short.to_owned(),
        None => name,
    }
}

fn swatch_label(family: &ThemeFamily, variant: &ThemeVariant) -> String {
    if !family.custom && !family.local {
        return variant_name(variant);
    }
    tf(
        "{theme} ({variant})",
        &[("theme", &family.label), ("variant", &variant.label)],
    )
    .to_string()
}

/// A bundled variant's name in a copy of its theme, short as on the card.
/// Names that only say light or dark, or repeat the theme's, are dropped.
fn copied_variant_name(family: &ThemeFamily, variant: &ThemeVariant) -> Option<String> {
    if is_alloy_variant(&variant.id) {
        return None;
    }
    let name = variant_short_name(family, variant);
    let plain = name.eq_ignore_ascii_case("light") || name.eq_ignore_ascii_case("dark");
    (name != family.label && !plain)
        .then(|| custom::cut_name(&name, THEME_VARIANT_NAME_MAX_LENGTH).to_owned())
}

/// The variant to open: the one on screen if it's among `sources`, else the
/// first for the shown appearance.
fn opening_variant(sources: &[ThemeVariant], variants: &[CustomVariant], cx: &App) -> String {
    let theme = cx.global::<AlloyTheme>();
    let appearance = theme.chosen_appearance();
    let shown_id = theme.chosen(appearance).id;
    sources
        .iter()
        .position(|variant| variant.id == shown_id)
        .and_then(|index| variants.get(index))
        .or_else(|| {
            variants
                .iter()
                .find(|variant| variant.appearance == appearance)
        })
        .or_else(|| variants.first())
        .map(|variant| variant.id.clone())
        .unwrap_or_default()
}

/// A new theme starts from whatever is on screen in each appearance.
fn create_seed(cx: &App) -> EditorSeed {
    let theme = cx.global::<AlloyTheme>();
    let variants = [Appearance::Light, Appearance::Dark]
        .into_iter()
        .map(|appearance| CustomVariant {
            id: match appearance {
                Appearance::Light => "light".into(),
                Appearance::Dark => "dark".into(),
            },
            name: None,
            appearance,
            colors: custom::canonical_colors(&theme.variant_colors(&theme.chosen(appearance))),
        })
        .collect();
    EditorSeed {
        theme_id: None,
        name: String::new(),
        variants,
        selected: match theme.chosen_appearance() {
            Appearance::Light => "light".into(),
            Appearance::Dark => "dark".into(),
        },
        guided: true,
    }
}

/// Copies every variant of `family`, with the colors it shows them in.
fn duplicate_seed(family: &ThemeFamily, cx: &App) -> EditorSeed {
    let theme = cx.global::<AlloyTheme>();
    let custom = family
        .custom
        .then(|| theme.custom.iter().find(|entry| entry.id == family.id))
        .flatten();
    let variants = match custom {
        Some(custom) => custom.variants.clone(),
        None => {
            let mut copied: Vec<CustomVariant> = Vec::new();
            for variant in &family.variants {
                copied.push(CustomVariant {
                    id: custom::new_variant_id(&copied),
                    name: copied_variant_name(family, variant),
                    appearance: variant.appearance,
                    colors: custom::canonical_colors(&theme.variant_colors(variant)),
                });
            }
            copied
        }
    };
    let taken: Vec<String> = theme
        .custom
        .iter()
        .map(|entry| entry.name.clone())
        .collect();
    EditorSeed {
        theme_id: None,
        name: custom::unique_name(&tf("{theme} copy", &[("theme", &family.label)]), &taken),
        selected: opening_variant(&family.variants, &variants, cx),
        variants,
        guided: custom.is_some_and(|custom| custom.guided),
    }
}

fn edit_seed(family: &ThemeFamily, custom: &CustomTheme, cx: &App) -> EditorSeed {
    EditorSeed {
        theme_id: Some(custom.id.clone()),
        name: custom.name.clone(),
        variants: custom.variants.clone(),
        selected: opening_variant(&family.variants, &custom.variants, cx),
        guided: custom.guided,
    }
}
