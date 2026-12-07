//! The floating theme editor (`theme-editor.tsx`). Every change previews
//! live in the appearance of the variant being edited; nothing is stored
//! until Save. The guided mode asks for a background and an accent and
//! derives the rest; Advanced exposes every role.

use std::collections::HashMap;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::hex_color_input::{HexColorEvent, HexColorInput};
use crate::i18n::t;
use crate::theme::custom::{
    self, CustomTheme, CustomVariant, MAX_THEME_VARIANTS, Role, THEME_NAME_MAX_LENGTH,
};
use crate::theme::{ActivePalette, Appearance, ThemeColors, sync};
use crate::ui::controls::Switch;
use crate::ui::menu::{Menu, MenuAlign, MenuEntry, Popup};
use crate::ui::smooth_scroll::SmoothScrollExt as _;
use crate::ui::text_field::TextField;
use crate::ui::toast::{Kind, Toast};
use crate::ui::{Button, ButtonSize, RADIUS_LG, RADIUS_MD, TextScale, icon};

/// What the editor opens with.
pub struct EditorSeed {
    /// The custom theme being edited; None creates a new one.
    pub theme_id: Option<String>,
    pub name: String,
    /// At least one.
    pub variants: Vec<CustomVariant>,
    /// The id of the variant to open.
    pub selected: String,
    /// Open in the two-color mode rather than with every role.
    pub guided: bool,
}

const ROLE_GROUPS: [(&str, &[Role]); 5] = [
    (
        "Surfaces",
        &[
            Role::Background,
            Role::Surface,
            Role::SurfaceRaised,
            Role::SurfaceSunken,
            Role::Input,
        ],
    ),
    (
        "Borders",
        &[Role::Border, Role::BorderStrong, Role::BorderEmphasis],
    ),
    (
        "Text",
        &[Role::Text, Role::TextMuted, Role::TextDim, Role::TextFaint],
    ),
    (
        "Accent",
        &[
            Role::Accent,
            Role::AccentForeground,
            Role::AccentHover,
            Role::AccentActive,
            Role::AccentDim,
        ],
    ),
    (
        "Status",
        &[
            Role::Success,
            Role::Warning,
            Role::Danger,
            Role::Info,
            Role::Live,
        ],
    ),
];

/// What the two-color mode shows; the palette is generated from these.
#[derive(Clone)]
struct GuidedSeed {
    background: String,
    accent: String,
}

fn guided_seed(colors: &ThemeColors) -> GuidedSeed {
    GuidedSeed {
        background: colors.background.clone(),
        accent: colors.accent.clone(),
    }
}

fn guided_seeds(variants: &[CustomVariant]) -> HashMap<String, GuidedSeed> {
    variants
        .iter()
        .map(|variant| (variant.id.clone(), guided_seed(&variant.colors)))
        .collect()
}

#[derive(Clone, Copy)]
enum GuidedField {
    Background,
    Accent,
}

pub struct ThemeEditor {
    theme_id: Option<String>,
    name: Entity<InputState>,
    variant_name: Entity<InputState>,
    filter: Entity<InputState>,
    variants: Vec<CustomVariant>,
    seeds: HashMap<String, GuidedSeed>,
    advanced: bool,
    selected_id: String,
    /// The variant whose name the name field shows.
    named_id: String,
    collapsed: bool,
    saving: bool,
    /// Flagged once a save was blocked, until the name is filled in.
    attempted: bool,
    add_menu: Popup,
    role_inputs: Vec<(Role, Entity<HexColorInput>)>,
    guided_background: Entity<HexColorInput>,
    guided_accent: Entity<HexColorInput>,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl ThemeEditor {
    pub fn new(seed: EditorSeed, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder(t("e.g. Aurora"), window, cx);
            state.set_value(seed.name.clone(), window, cx);
            state
        });
        let variant_name = cx.new(|cx| InputState::new(window, cx));
        let filter = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_placeholder(t("Filter colors"), window, cx);
            state
        });
        let selected = seed
            .variants
            .iter()
            .find(|variant| variant.id == seed.selected)
            .or(seed.variants.first())
            .cloned()
            .expect("a theme has a variant");
        let mut subscriptions = vec![
            cx.subscribe_in(&name, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(&filter, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe_in(
                &variant_name,
                window,
                |this, input, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        let name = input.read(cx).value().to_string();
                        this.update_selected(|variant| variant.name = Some(name), window, cx);
                    }
                },
            ),
        ];
        let mut role_inputs = Vec::new();
        for (_, roles) in ROLE_GROUPS {
            for &role in roles {
                let input = cx.new(|cx| HexColorInput::new(selected.colors.get(role), window, cx));
                subscriptions.push(cx.subscribe_in(
                    &input,
                    window,
                    move |this, _, event: &HexColorEvent, window, cx| {
                        let HexColorEvent::Change(value) = event;
                        this.update_role(role, value.clone(), window, cx);
                    },
                ));
                role_inputs.push((role, input));
            }
        }
        let guided_input = |field: GuidedField,
                            value: &str,
                            subscriptions: &mut Vec<Subscription>,
                            window: &mut Window,
                            cx: &mut Context<Self>| {
            let input = cx.new(|cx| HexColorInput::new(value, window, cx));
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                move |this, _, event: &HexColorEvent, window, cx| {
                    let HexColorEvent::Change(value) = event;
                    this.update_guided(field, value.clone(), window, cx);
                },
            ));
            input
        };
        let guided_background = guided_input(
            GuidedField::Background,
            &selected.colors.background,
            &mut subscriptions,
            window,
            cx,
        );
        let guided_accent = guided_input(
            GuidedField::Accent,
            &selected.colors.accent,
            &mut subscriptions,
            window,
            cx,
        );
        cx.on_release(|_, cx| sync::end_preview(cx)).detach();
        let mut editor = Self {
            theme_id: seed.theme_id,
            name,
            variant_name,
            filter,
            seeds: guided_seeds(&seed.variants),
            variants: seed.variants,
            advanced: !seed.guided,
            selected_id: selected.id.clone(),
            named_id: String::new(),
            collapsed: false,
            saving: false,
            attempted: false,
            add_menu: Popup::default(),
            role_inputs,
            guided_background,
            guided_accent,
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        editor.changed(window, cx);
        editor
    }

    /// Removing a variant always leaves at least one.
    fn selected(&self) -> &CustomVariant {
        self.variants
            .iter()
            .find(|variant| variant.id == self.selected_id)
            .unwrap_or(&self.variants[0])
    }

    fn seed_for(&self, variant: &CustomVariant) -> GuidedSeed {
        self.seeds
            .get(&variant.id)
            .cloned()
            .unwrap_or_else(|| guided_seed(&variant.colors))
    }

    /// Brings every field in line with the selected variant and previews it.
    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.selected().clone();
        let placeholder = custom::unnamed_label(&self.variants, &selected.id, selected.appearance);
        let switched = self.named_id != selected.id;
        self.named_id = selected.id.clone();
        self.variant_name.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx);
            if switched {
                input.set_value(selected.name.clone().unwrap_or_default(), window, cx);
            }
        });
        for (role, input) in &self.role_inputs {
            let value = selected.colors.get(*role).to_owned();
            input.update(cx, |input, cx| input.set_value(&value, window, cx));
        }
        let seed = self.seed_for(&selected);
        self.guided_background.update(cx, |input, cx| {
            input.set_value(&seed.background, window, cx)
        });
        self.guided_accent
            .update(cx, |input, cx| input.set_value(&seed.accent, window, cx));
        sync::preview(selected.appearance, selected.colors.clone(), cx);
        cx.notify();
    }

    fn update_selected(
        &mut self,
        change: impl FnOnce(&mut CustomVariant),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.selected().id.clone();
        if let Some(variant) = self.variants.iter_mut().find(|variant| variant.id == id) {
            change(variant);
        }
        self.changed(window, cx);
    }

    fn update_guided(
        &mut self,
        field: GuidedField,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = self.selected().clone();
        let mut seed = self.seed_for(&selected);
        match field {
            GuidedField::Background => seed.background = value,
            GuidedField::Accent => seed.accent = value,
        }
        let colors = custom::generate_colors(selected.appearance, &seed.background, &seed.accent);
        self.seeds.insert(selected.id.clone(), seed);
        self.update_selected(|variant| variant.colors = colors, window, cx);
    }

    /// The accent's hover, pressed, and text colors follow it; they can be
    /// tuned again afterwards.
    fn update_role(
        &mut self,
        role: Role,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next = self.selected().colors.with(role, value);
        let colors = if role == Role::Accent {
            custom::with_derived_accent_family(&next)
        } else {
            next
        };
        self.update_selected(|variant| variant.colors = colors, window, cx);
    }

    /// Guided fields pick up from wherever the hand edits left the palettes.
    fn toggle_advanced(&mut self, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.advanced = next;
        if !next {
            self.seeds = guided_seeds(&self.variants);
        }
        self.changed(window, cx);
    }

    fn select(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.selected_id = id;
        self.changed(window, cx);
    }

    fn insert_variant(
        &mut self,
        variant: CustomVariant,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.seeds
            .insert(variant.id.clone(), guided_seed(&variant.colors));
        self.selected_id = variant.id.clone();
        let index = index.min(self.variants.len());
        self.variants.insert(index, variant);
        self.changed(window, cx);
    }

    /// A fresh palette on the appearance's default background, keeping the
    /// selected variant's accent. It joins the theme's other variants for
    /// that appearance, light ones first.
    fn add_variant(&mut self, target: Appearance, window: &mut Window, cx: &mut Context<Self>) {
        let accent = self.selected().colors.accent.clone();
        let last = self
            .variants
            .iter()
            .rposition(|variant| variant.appearance == target);
        let index = match (last, target) {
            (Some(last), _) => last + 1,
            (None, Appearance::Light) => 0,
            (None, Appearance::Dark) => self.variants.len(),
        };
        let variant = CustomVariant {
            id: custom::new_variant_id(&self.variants),
            name: None,
            appearance: target,
            colors: custom::generate_colors(target, custom::default_background(target), &accent),
        };
        self.insert_variant(variant, index, window, cx);
    }

    fn duplicate_variant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.selected().clone();
        let index = self
            .variants
            .iter()
            .position(|variant| variant.id == selected.id)
            .map_or(self.variants.len(), |index| index + 1);
        let name = selected
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(|name| {
                let copy = crate::i18n::tf("{theme} copy", &[("theme", &name)]);
                custom::cut_name(&copy, custom::THEME_VARIANT_NAME_MAX_LENGTH).to_owned()
            });
        let variant = CustomVariant {
            id: custom::new_variant_id(&self.variants),
            name,
            ..selected
        };
        self.insert_variant(variant, index, window, cx);
    }

    fn remove_variant(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.variants.len() < 2 {
            return;
        }
        let id = self.selected().id.clone();
        let index = self
            .variants
            .iter()
            .position(|variant| variant.id == id)
            .unwrap_or(0);
        self.variants.retain(|variant| variant.id != id);
        self.selected_id = self.variants[index.min(self.variants.len() - 1)].id.clone();
        self.changed(window, cx);
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        crate::settings::set_overlay(None, cx);
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.attempted = true;
        let name = self.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.collapsed = false;
            let focus = self.name.read(cx).focus_handle(cx);
            focus.focus(window, cx);
            cx.notify();
            return;
        }
        let theme = CustomTheme {
            id: self.theme_id.clone().unwrap_or_else(custom::new_theme_id),
            name: custom::cut_name(&name, THEME_NAME_MAX_LENGTH).to_owned(),
            variants: self
                .variants
                .iter()
                .map(|variant| CustomVariant {
                    name: variant.name.as_deref().and_then(custom::clean_variant_name),
                    colors: custom::canonical_colors(&variant.colors),
                    ..variant.clone()
                })
                .collect(),
            guided: !self.advanced,
        };
        let creating = self.theme_id.is_none();
        self.saving = true;
        cx.notify();
        let task = sync::save_theme(theme, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, _, cx| {
                this.saving = false;
                match result {
                    Ok(saved) => {
                        if creating {
                            sync::select_family(&saved.id, cx);
                        }
                        this.close(cx);
                    }
                    Err(error) => {
                        let message = error.to_string();
                        let message = message.trim();
                        let mut toast = Toast::new(Kind::Error, t("Couldn't save theme"));
                        if !message.is_empty() {
                            toast = toast.description(t(message));
                        }
                        toast.show(cx);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// A grid label: the grid makes the web's `<label>` a block, so its line
    /// keeps `text-sm`'s 16px.
    fn label(text: SharedString) -> Div {
        div().w(px(104.)).flex_none().fs_sm().medium().child(text)
    }

    fn render_variants(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let full = self.variants.len() >= MAX_THEME_VARIANTS;
        let selected_id = self.selected().id.clone();
        let chips = self.variants.iter().map(|variant| {
            let active = variant.id == selected_id;
            let id = variant.id.clone();
            let hover_border = p.border_strong;
            let hover_text = p.foreground;
            div()
                .id(SharedString::from(format!("variant-{}", variant.id)))
                .flex()
                .h(px(28.))
                .max_w_full()
                .min_w_0()
                .items_center()
                .gap(px(6.))
                .px(px(8.))
                .rounded(px(RADIUS_MD))
                .border_1()
                .fs_xs()
                .medium()
                .cursor_pointer()
                .map(|this| {
                    if active {
                        this.border_color(p.accent_border)
                            .bg(p.accent_soft)
                            .text_color(p.foreground)
                    } else {
                        this.border_color(p.border)
                            .text_color(p.foreground_dim)
                            .hover(move |style| {
                                style.border_color(hover_border).text_color(hover_text)
                            })
                    }
                })
                .on_click(
                    cx.listener(move |this, _, window, cx| this.select(id.clone(), window, cx)),
                )
                .child(
                    icon(match variant.appearance {
                        Appearance::Light => "sun",
                        Appearance::Dark => "moon",
                    })
                    .size(px(14.))
                    .flex_none(),
                )
                .child(
                    div()
                        .truncate()
                        .child(custom::variant_label(&self.variants, variant)),
                )
        });
        let this = cx.entity().downgrade();
        let add_item = |appearance: Appearance| {
            let this = this.clone();
            MenuEntry::item(
                match appearance {
                    Appearance::Light => "add-light-variant",
                    Appearance::Dark => "add-dark-variant",
                },
                match appearance {
                    Appearance::Light => t("Light variant"),
                    Appearance::Dark => t("Dark variant"),
                },
                move |window, cx| {
                    this.update(cx, |editor, cx| editor.add_variant(appearance, window, cx))
                        .ok();
                },
            )
            .icon(match appearance {
                Appearance::Light => "sun",
                Appearance::Dark => "moon",
            })
        };
        let dismiss = this.clone();
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .children(chips)
            .child(
                div()
                    .relative()
                    .child(
                        Button::new("add-variant")
                            .ghost()
                            .size(ButtonSize::IconSm)
                            .icon("plus")
                            .disabled(full)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.add_menu.toggle();
                                cx.notify();
                            })),
                    )
                    .when(self.add_menu.is_open(), |this| {
                        this.child(
                            Menu::new("add-variant-menu", move |_, cx| {
                                dismiss
                                    .update(cx, |editor, cx| {
                                        editor.add_menu.dismiss();
                                        cx.notify();
                                    })
                                    .ok();
                            })
                            .align(MenuAlign::Start)
                            .min_width(160.)
                            .offset(6.)
                            .entry(add_item(Appearance::Light))
                            .entry(add_item(Appearance::Dark)),
                        )
                    }),
            )
    }

    fn color_field(label: SharedString, input: &Entity<HexColorInput>, cx: &App) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(RADIUS_MD))
            .px(px(6.))
            .py(px(4.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .fs_sm()
                    .text_color(cx.palette().foreground_muted)
                    .child(label),
            )
            .child(div().w(px(160.)).flex_none().child(input.clone()))
    }

    fn render_colors(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let query = self.filter.read(cx).value().trim().to_lowercase();
        let header = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(div().flex_1().fs_sm().medium().child(t("Colors")))
            .when(self.advanced, |this| {
                this.child(
                    div()
                        .w(px(128.))
                        .child(TextField::new(&self.filter).height(28.)),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .fs_xs()
                    .medium()
                    .child(t("Advanced"))
                    .child(
                        Switch::new("theme-editor-advanced", self.advanced)
                            .small()
                            .on_change({
                                let this = cx.entity().downgrade();
                                move |checked, window, cx| {
                                    this.update(cx, |editor, cx| {
                                        editor.toggle_advanced(checked, window, cx)
                                    })
                                    .ok();
                                }
                            }),
                    ),
            );
        let body: AnyElement = if self.advanced {
            let groups = ROLE_GROUPS.iter().filter_map(|(label, roles)| {
                let fields: Vec<Div> = roles
                    .iter()
                    .filter(|role| {
                        query.is_empty() || t(role.label()).to_lowercase().contains(&query)
                    })
                    .filter_map(|role| {
                        let input = self
                            .role_inputs
                            .iter()
                            .find(|(candidate, _)| candidate == role)?;
                        Some(Self::color_field(t(role.label()), &input.1, cx))
                    })
                    .collect();
                (!fields.is_empty()).then(|| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .px(px(6.))
                                .fs_xs()
                                .medium()
                                .text_color(p.foreground_faint)
                                .child(t(label)),
                        )
                        .children(fields)
                })
            });
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .children(groups)
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .px(px(6.))
                        .pb(px(4.))
                        .fs_xs()
                        .text_color(p.foreground_dim)
                        .child(t("Pick two colors; Alloy derives the rest.")),
                )
                .child(Self::color_field(
                    t("Background"),
                    &self.guided_background,
                    cx,
                ))
                .child(Self::color_field(t("Accent"), &self.guided_accent, cx))
                .into_any_element()
        };
        let full = self.variants.len() >= MAX_THEME_VARIANTS;
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(header)
            .child(body)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(4.))
                    .child(
                        Button::new("duplicate-variant")
                            .ghost()
                            .small()
                            .icon("copy")
                            .label(t("Duplicate variant"))
                            .disabled(full)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.duplicate_variant(window, cx)
                            })),
                    )
                    .when(self.variants.len() > 1, |this| {
                        this.child(
                            Button::new("remove-variant")
                                .ghost()
                                .small()
                                .icon("trash")
                                .label(t("Remove variant"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.remove_variant(window, cx)
                                })),
                        )
                    }),
            )
    }
}

impl Render for ThemeEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let title = if self.theme_id.is_some() {
            t("Edit theme")
        } else {
            t("Create theme")
        };
        // `w-[min(24rem,calc(100%-2rem))]` and `max-h-[min(42rem,…)]` of the
        // settings dialog it floats in.
        let viewport = window.viewport_size();
        let dialog_width = (viewport.width - px(32.)).min(px(1280.));
        let dialog_height = (viewport.height * 0.94).min(px(1040.));
        let width = px(384.).min(dialog_width - px(32.));
        let max_height = px(672.).min(dialog_height - px(32.));
        let name_missing = self.attempted && self.name.read(cx).value().trim().is_empty();
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .py(px(8.))
            .pr(px(8.))
            .pl(px(14.))
            .border_b_1()
            .border_color(p.border)
            .child(
                icon("palette")
                    .size(px(16.))
                    .text_color(p.accent)
                    .flex_none(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().fs_sm().semibold().child(title.clone()))
                    .child(
                        div()
                            .truncate()
                            .fs_xs()
                            .text_color(p.foreground_dim)
                            .child(t("Changes preview live")),
                    ),
            )
            .child(
                Button::new("theme-editor-collapse")
                    .ghost()
                    .size(ButtonSize::IconSm)
                    .icon(if self.collapsed {
                        "chevron-up"
                    } else {
                        "chevron-down"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.collapsed = !this.collapsed;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("theme-editor-close")
                    .ghost()
                    .size(ButtonSize::IconSm)
                    .icon("x")
                    .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
            );
        div()
            .id("theme-editor")
            .occlude()
            .flex()
            .flex_col()
            .w(width)
            .max_h(max_height)
            .overflow_hidden()
            .rounded(px(RADIUS_LG))
            .border_1()
            .border_color(p.border)
            .bg(p.surface_raised)
            .text_color(p.foreground)
            .shadow(crate::ui::dialog::floating_shadow(cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(header)
            .when(!self.collapsed, |this| {
                this.child(
                    div()
                        .id("theme-editor-body")
                        .flex()
                        .flex_col()
                        .min_h_0()
                        .flex_shrink(1.)
                        .gap(px(16.))
                        .p(px(14.))
                        .overflow_y_scroll()
                        .smooth_scroll(&self.scroll)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(12.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(12.))
                                        .child(Self::label(t("Theme name")))
                                        .child(div().flex_1().min_w_0().child(
                                            TextField::new(&self.name).invalid(name_missing),
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_start()
                                        .gap(px(12.))
                                        .child(Self::label(t("Variants")).pt(px(4.)))
                                        .child(self.render_variants(cx)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(12.))
                                        .child(Self::label(t("Variant name")))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .child(TextField::new(&self.variant_name)),
                                        ),
                                ),
                        )
                        .child(self.render_colors(cx)),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_end()
                        .gap(px(8.))
                        .px(px(14.))
                        .py(px(10.))
                        .border_t_1()
                        .border_color(p.border)
                        .child(
                            Button::new("theme-editor-cancel")
                                .ghost()
                                .small()
                                .label(t("Cancel"))
                                .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                        )
                        .child(
                            Button::new("theme-editor-save")
                                .primary()
                                .small()
                                .label(if self.theme_id.is_some() {
                                    t("Save theme")
                                } else {
                                    t("Create theme")
                                })
                                .disabled(self.saving)
                                .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                        ),
                )
            })
    }
}
