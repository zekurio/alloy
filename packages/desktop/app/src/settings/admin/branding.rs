//! Settings › Administration › Branding (`AdminAppearancePanel`,
//! `AppearanceSettingsContent`): the server's accent colors
//! (`AdminAccentSettings`) and the login backdrop with its preview
//! (`LoginAppearancePreview`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use reqwest::Method;
use serde_json::json;

use super::{SaveBarForm, frame, pending, reset_button};
use crate::api::AccentColors;
use crate::api::admin::{AdminConfig, LoginBackdrop};
use crate::app::AppState;
use crate::components::color_picker::ColorPicker;
use crate::i18n::{t, tf};
use crate::settings::admin as admin_config;
use crate::settings::panel::{Row, sections, subsection, text};
use crate::settings::save::FormSnapshot;
use crate::theme::color::{self, Rgba};
use crate::theme::{
    ActivePalette, AlloyTheme, Appearance, DEFAULT_DARK, DEFAULT_LIGHT, ServerAccents,
};
use crate::ui::controls::{Slider, Switch, field, setting_rows};
use crate::ui::toast;
use crate::ui::{Button, RADIUS_LG, RADIUS_MD, TextScale, icon_sized, separator};
use crate::{images, runtime, shell};

/// Blurred thumbnails by image URL and size; None while one fails.
type BlurCache = HashMap<(String, u32), Option<Arc<RenderImage>>>;

/// `ACCENT_PRESETS` after Alloy's own: one hue each, in a shade per
/// appearance.
const ACCENT_PRESETS: [(&str, &str); 8] = [
    ("#3b5bdb", "#6d8cf5"),
    ("#0369a1", "#38bdf8"),
    ("#0f766e", "#2dd4bf"),
    ("#13793a", "#4ade80"),
    ("#975c06", "#facc15"),
    ("#bb3e0b", "#fb923c"),
    ("#be123c", "#f43f5e"),
    ("#be185d", "#ec4899"),
];

/// The backdrop wall's rows drift along a 15° slope (`SLOPE_DEGREES`); here
/// each row is shifted to follow it.
const SLOPE: f32 = 0.268;
/// `MIN_TILES_PER_COPY`.
const MIN_TILES: usize = 16;
/// `LIGHT_WALL_OPACITY_RATIO`: light themes show the wall at a fraction of
/// its strength.
const LIGHT_WALL_OPACITY: f32 = 0.35;

#[derive(Clone, Copy, PartialEq)]
enum PreviewMode {
    Login,
    SignUp,
}

pub struct AdminBrandingPanel {
    config: Option<Rc<AdminConfig>>,
    /// The accent draft; none follows Alloy's own.
    accents: AccentColors,
    saving_accents: bool,
    blur_px: f32,
    darken_opacity: f32,
    saving_splash: bool,
    toggling_splash: bool,
    mode: PreviewMode,
    backdrops: Option<Vec<LoginBackdrop>>,
    loading_backdrops: bool,
    /// Backdrop thumbnails shrunk to a few pixels per blur level, by URL and
    /// width. Drawn back at full size, they blend like the web's `blur()`.
    blurred: RefCell<BlurCache>,
    accent_form: SaveBarForm,
    splash_form: SaveBarForm,
}

impl AdminBrandingPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        admin_config::load(cx);
        admin_config::observe(window, cx, Self::adopt);
        // Leaving without saving drops the preview.
        cx.on_release(|this: &mut Self, cx| {
            if let Some(config) = &this.config {
                set_server_accents(&config.appearance.accent_colors, cx);
            }
        })
        .detach();
        Self {
            config: None,
            accents: AccentColors::default(),
            saving_accents: false,
            blur_px: 0.,
            darken_opacity: 0.,
            saving_splash: false,
            toggling_splash: false,
            mode: PreviewMode::Login,
            backdrops: None,
            loading_backdrops: false,
            blurred: RefCell::default(),
            accent_form: SaveBarForm::new("admin-accent", cx),
            splash_form: SaveBarForm::new("admin-login-splash", cx),
        }
    }

    /// The forms take over a refetched config only while untouched.
    fn adopt(&mut self, config: Rc<AdminConfig>, _window: &mut Window, cx: &mut Context<Self>) {
        let first = self.config.is_none();
        if first || !self.accents_dirty() {
            self.accents = config.appearance.accent_colors.clone();
            set_server_accents(&self.accents, cx);
        }
        if first || !self.splash_dirty() {
            self.blur_px = config.appearance.login_splash.blur_px;
            self.darken_opacity = config.appearance.login_splash.darken_opacity;
        }
        self.config = Some(config);
        self.load_backdrops(cx);
        cx.notify();
    }

    fn saved(&self) -> Option<&AdminConfig> {
        self.config.as_deref()
    }

    fn accents_dirty(&self) -> bool {
        self.saved()
            .is_some_and(|config| self.accents != config.appearance.accent_colors)
    }

    fn splash_dirty(&self) -> bool {
        self.saved().is_some_and(|config| {
            let saved = &config.appearance.login_splash;
            self.blur_px != saved.blur_px || self.darken_opacity != saved.darken_opacity
        })
    }

    /// Changes the accent draft and previews it right away.
    fn set_accents(&mut self, accents: AccentColors, cx: &mut Context<Self>) {
        self.accents = accents;
        set_server_accents(&self.accents, cx);
        cx.notify();
    }

    fn save_accents(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let body =
            json!({ "accentColors": { "light": self.accents.light, "dark": self.accents.dark } });
        self.saving_accents = true;
        cx.notify();
        let task = admin_config::save(Method::PATCH, "appearance", body, true, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.saving_accents = false;
                if let Ok(config) = &result {
                    this.set_accents(config.appearance.accent_colors.clone(), cx);
                }
                cx.notify();
            })
            .ok();
            result.map(|_| ())
        })
    }

    fn discard_accents(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(saved) = self
            .saved()
            .map(|config| config.appearance.accent_colors.clone())
        {
            self.set_accents(saved, cx);
        }
    }

    fn save_splash(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let body = json!({ "loginSplash": {
            "blurPx": self.blur_px.round() as i64,
            "darkenOpacity": (self.darken_opacity as f64 * 100.).round() / 100.,
        } });
        self.saving_splash = true;
        cx.notify();
        let task = admin_config::save(Method::PATCH, "appearance", body, true, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.saving_splash = false;
                if let Ok(config) = &result {
                    this.blur_px = config.appearance.login_splash.blur_px;
                    this.darken_opacity = config.appearance.login_splash.darken_opacity;
                }
                cx.notify();
            })
            .ok();
            result.map(|_| ())
        })
    }

    fn discard_splash(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(saved) = self
            .saved()
            .map(|config| config.appearance.login_splash.clone())
        {
            self.blur_px = saved.blur_px;
            self.darken_opacity = saved.darken_opacity;
            cx.notify();
        }
    }

    /// The backdrop switch applies at once.
    fn toggle_splash(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.toggling_splash {
            return;
        }
        self.toggling_splash = true;
        cx.notify();
        let task = admin_config::save(
            Method::PATCH,
            "appearance",
            json!({ "loginSplash": { "enabled": enabled } }),
            true,
            cx,
        );
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.toggling_splash = false;
                if let Err(error) = result {
                    toast::error(error, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The thumbnails behind the login form, fetched once the backdrop is on.
    fn load_backdrops(&mut self, cx: &mut Context<Self>) {
        let enabled = self
            .saved()
            .is_some_and(|config| config.appearance.login_splash.enabled);
        if !enabled || self.backdrops.is_some() || self.loading_backdrops {
            return;
        }
        let Some(api) = AppState::api(cx) else { return };
        self.loading_backdrops = true;
        let task = runtime::io(async move { api.login_backdrops().await });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.loading_backdrops = false;
                // A failed load shows no wall, as on the login page.
                this.backdrops = Some(result.unwrap_or_default());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// `AdminAccentSettings`.
    fn accent_settings(&self, config: &AdminConfig, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        let defaults = &config.defaults.appearance.accent_colors;
        let light_default = default_accent(Appearance::Light, cx);
        let dark_default = default_accent(Appearance::Dark, cx);
        let accent = |appearance: Appearance| match appearance {
            Appearance::Light => self
                .accents
                .light
                .clone()
                .unwrap_or_else(|| light_default.clone()),
            Appearance::Dark => self
                .accents
                .dark
                .clone()
                .unwrap_or_else(|| dark_default.clone()),
        };
        let presets = std::iter::once((light_default.clone(), dark_default.clone()))
            .chain(ACCENT_PRESETS.map(|(light, dark)| (light.to_owned(), dark.to_owned())))
            .enumerate()
            .map(|(index, (light, dark))| {
                let name: SharedString = if index == 0 {
                    t("Alloy default")
                } else {
                    format!("{light} / {dark}").into()
                };
                let selected =
                    accent(Appearance::Light) == light && accent(Appearance::Dark) == dark;
                let ring = |color: Hsla| {
                    vec![
                        BoxShadow {
                            color,
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(0.),
                            spread_radius: px(4.),
                            inset: false,
                        },
                        BoxShadow {
                            color: p.background,
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(0.),
                            spread_radius: px(2.),
                            inset: false,
                        },
                    ]
                };
                let hover_ring = ring(p.border_emphasis);
                let (from, to) = (
                    color::color_or(&light, &light),
                    color::color_or(&dark, &dark),
                );
                let accents = AccentColors {
                    light: stored_accent(&light, cx, Appearance::Light),
                    dark: stored_accent(&dark, cx, Appearance::Dark),
                };
                div()
                    .id(("accent-preset", index))
                    .flex_none()
                    .size_7()
                    .rounded_full()
                    .cursor_pointer()
                    // A hard stop on the diagonal: light above, dark below.
                    .bg(linear_gradient(
                        135.,
                        linear_color_stop(from.hsla(), 0.5),
                        linear_color_stop(to.hsla(), 0.5),
                    ))
                    .map(|this| {
                        if selected {
                            this.shadow(ring(p.foreground))
                        } else {
                            this.hover(move |style| style.shadow(hover_ring.clone()))
                        }
                    })
                    .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_accents(accents.clone(), cx)),
                    )
            })
            .collect::<Vec<_>>();
        let picker = |appearance: Appearance, cx: &mut Context<Self>| {
            let view = cx.weak_entity();
            div()
                .flex()
                .items_center()
                .gap_2()
                .fs_sm()
                .text_color(p.foreground_dim)
                .child(match appearance {
                    Appearance::Light => t("Light"),
                    Appearance::Dark => t("Dark"),
                })
                .child(
                    ColorPicker::new(
                        match appearance {
                            Appearance::Light => "accent-light",
                            Appearance::Dark => "accent-dark",
                        },
                        accent(appearance),
                    )
                    .hex_input()
                    .on_change(move |value, _, cx| {
                        view.update(cx, |this, cx| {
                            let stored = stored_accent(&value, cx, appearance);
                            let mut accents = this.accents.clone();
                            match appearance {
                                Appearance::Light => accents.light = stored,
                                Appearance::Dark => accents.dark = stored,
                            }
                            this.set_accents(accents, cx);
                        })
                        .ok();
                    }),
                )
        };
        let reset_to = defaults.clone();
        let view = cx.weak_entity();
        let reset = reset_button(
            "accent-reset",
            self.accents != *defaults,
            &accent_label(defaults, &light_default, &dark_default),
            self.saving_accents,
            move |_, cx| {
                let accents = reset_to.clone();
                view.update(cx, |this, cx| this.set_accents(accents, cx))
                    .ok();
            },
        );
        subsection(
            t("Accent color"),
            text(t(
                "Colors buttons, links, and highlights in the Alloy theme for everyone on this server.",
            )),
            None,
            cx,
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x_6()
                .gap_y_4()
                .child(div().flex().flex_wrap().gap(px(10.)).children(presets))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_4()
                        .child(picker(Appearance::Light, cx))
                        .child(picker(Appearance::Dark, cx))
                        .children(reset),
                ),
        )
    }

    /// The login backdrop switch, its preview, and the blur and fade
    /// treatment.
    fn backdrop_settings(
        &self,
        config: &AdminConfig,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let splash = &config.appearance.login_splash;
        let view = cx.weak_entity();
        let switch = Switch::new("login-splash", splash.enabled)
            .disabled(self.toggling_splash)
            .on_change(move |enabled, _, cx| {
                view.update(cx, |this, cx| this.toggle_splash(enabled, cx))
                    .ok();
            });
        subsection(
            t("Login backdrop"),
            text(t("The generated wall of clip thumbnails behind the login form.")),
            None,
            cx,
        )
        .child(setting_rows(
            [Row::new(t("Show the backdrop"))
                .description(t(
                    "Show a sloped, scrolling wall of random public clip thumbnails behind the login form.",
                ))
                .align_start()
                .control(switch)
                .into_any_element()],
            cx,
        ))
        .child(self.preview(config, window, cx))
    }

    /// `LoginAppearancePreview`: the login or sign-up page as visitors see
    /// it, with the draft treatment.
    fn preview(&self, config: &AdminConfig, window: &Window, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        let sign_up_open = can_sign_up(config);
        // With no sign-up methods the form would be empty, as on the real
        // page.
        let mode = if sign_up_open {
            self.mode
        } else {
            PreviewMode::Login
        };
        let mode_button =
            |id: &'static str, label: SharedString, target: PreviewMode, cx: &mut Context<Self>| {
                let active = mode == target;
                let disabled = target == PreviewMode::SignUp && !sign_up_open;
                let hover = p.foreground;
                div()
                    .id(id)
                    .px_3()
                    .py_1()
                    .rounded(px(5.))
                    .fs_xs()
                    .medium()
                    .map(|this| {
                        if active {
                            this.bg(p.surface_raised).text_color(p.foreground)
                        } else {
                            this.text_color(p.foreground_muted)
                        }
                    })
                    .map(|this| {
                        if disabled {
                            this.opacity(0.5).tooltip(|window, cx| {
                                Tooltip::new(t("Sign-ups are disabled")).build(window, cx)
                            })
                        } else {
                            this.cursor_pointer()
                                .hover(move |style| style.text_color(hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.mode = target;
                                    cx.notify();
                                }))
                        }
                    })
                    .child(label)
            };
        let blur_default = config.defaults.appearance.login_splash.blur_px;
        let darken_default = config.defaults.appearance.login_splash.darken_opacity;
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .fs_xs()
                            .text_color(p.foreground_dim)
                            .child(match mode {
                                PreviewMode::Login => t("Login page preview"),
                                PreviewMode::SignUp => t("Sign-up page preview"),
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .p(px(2.))
                            .rounded(px(RADIUS_MD))
                            .border_1()
                            .border_color(p.border)
                            .child(mode_button(
                                "preview-login",
                                t("Login"),
                                PreviewMode::Login,
                                cx,
                            ))
                            .child(mode_button(
                                "preview-sign-up",
                                t("Sign up"),
                                PreviewMode::SignUp,
                                cx,
                            )),
                    ),
            )
            .child(
                div()
                    .relative()
                    .h(px(480.))
                    .w_full()
                    .overflow_hidden()
                    .rounded(px(RADIUS_LG))
                    .border_1()
                    .border_color(p.border)
                    .bg(p.background)
                    .when(config.appearance.login_splash.enabled, |this| {
                        this.child(self.wall(window, cx))
                    })
                    .child(
                        div()
                            .absolute()
                            .top_8()
                            .left_10()
                            .child(shell::logo(36., true, cx)),
                    )
                    .child(
                        div().size_full().child(
                            div()
                                .flex()
                                .min_h_full()
                                .items_center()
                                .justify_center()
                                .px_10()
                                .py_24()
                                .child(div().w_full().max_w(px(384.)).child(match mode {
                                    PreviewMode::Login => login_form(config, cx),
                                    PreviewMode::SignUp => sign_up_form(config, cx),
                                })),
                        ),
                    )
                    // The preview shows the real buttons, but clicks must not
                    // reach them.
                    .child(
                        div()
                            .id("preview-shield")
                            .absolute()
                            .inset_0()
                            .block_mouse_except_scroll(),
                    ),
            )
            .child(
                // `BackdropTreatmentControls`.
                div()
                    .flex()
                    .gap_4()
                    .child(self.treatment(
                        "splash-blur",
                        t("Blur"),
                        format!("{}{}", self.blur_px, t("px")),
                        (self.blur_px, 0., 48., 1.),
                        reset_button(
                            "splash-blur-reset",
                            self.blur_px != blur_default,
                            &format!("{blur_default}{}", t("px")),
                            self.saving_splash,
                            {
                                let view = cx.weak_entity();
                                move |_, cx| {
                                    view.update(cx, |this, cx| {
                                        this.blur_px = blur_default;
                                        cx.notify();
                                    })
                                    .ok();
                                }
                            },
                        ),
                        |this, value| this.blur_px = value.round(),
                        cx,
                    ))
                    .child(self.treatment(
                        "splash-fade",
                        t("Fade"),
                        format!("{}%", (self.darken_opacity * 100.).round()),
                        (self.darken_opacity, 0., 1., 0.01),
                        reset_button(
                            "splash-fade-reset",
                            self.darken_opacity != darken_default,
                            &format!("{}%", (darken_default * 100.).round()),
                            self.saving_splash,
                            {
                                let view = cx.weak_entity();
                                move |_, cx| {
                                    view.update(cx, |this, cx| {
                                        this.darken_opacity = darken_default;
                                        cx.notify();
                                    })
                                    .ok();
                                }
                            },
                        ),
                        |this, value| this.darken_opacity = (value * 100.).round() / 100.,
                        cx,
                    )),
            )
    }

    /// One treatment slider with its label, value, and reset.
    #[allow(clippy::too_many_arguments)]
    fn treatment(
        &self,
        id: &'static str,
        label: SharedString,
        value_label: String,
        (value, min, max, step): (f32, f32, f32, f32),
        reset: Option<AnyElement>,
        set: fn(&mut Self, f32),
        cx: &mut Context<Self>,
    ) -> Div {
        let p = cx.palette().clone();
        let view = cx.weak_entity();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .fs_sm()
                    .medium()
                    .child(label)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .children(reset.map(|reset| div().my(px(-4.)).child(reset)))
                            .child(
                                div()
                                    .fs_xs()
                                    .text_color(p.foreground_dim)
                                    .child(value_label),
                            ),
                    ),
            )
            .child(
                Slider::new(id, value)
                    .range(min, max)
                    .step(step)
                    .disabled(self.saving_splash)
                    .on_change(move |value, _, cx| {
                        view.update(cx, |this, cx| {
                            set(this, value);
                            cx.notify();
                        })
                        .ok();
                    }),
            )
    }

    /// `LoginBackdrop` held still: rows of clip thumbnails shifted along the
    /// slope, blurred and faded by the draft treatment.
    fn wall(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = cx.palette().clone();
        let Some(api) = AppState::api(cx) else {
            return div().into_any_element();
        };
        let urls: Vec<String> = self
            .backdrops
            .iter()
            .flatten()
            .map(|clip| api.backdrop_url(clip))
            .collect();
        if urls.is_empty() {
            return div().into_any_element();
        }
        // `h-[clamp(120px,15vh,200px)]`, 16:9 tiles, 12px apart.
        let height = (f32::from(window.viewport_size().height) * 0.15).clamp(120., 200.);
        let width = height * 16. / 9.;
        let pitch = height + 12.;
        let rows = (480. / pitch).ceil() as usize + 1;
        let light = cx.global::<AlloyTheme>().appearance == Appearance::Light;
        let opacity = (1. - self.darken_opacity) * if light { LIGHT_WALL_OPACITY } else { 1. };
        let tile_bg = p.foreground.opacity(0.05);
        let tiles = MIN_TILES.max(urls.len());
        // Pixels about twice the blur radius wide.
        let columns =
            (self.blur_px >= 1.).then(|| (width / (2. * self.blur_px)).round().max(2.) as u32);
        let mut wall = div().absolute().inset_0().opacity(opacity);
        for row in 0..rows {
            let shift = (row as f32 * pitch * SLOPE) % (width + 12.);
            let tiles: Vec<AnyElement> = (0..tiles)
                .map(|tile| {
                    let url = &urls[(row + tile) % urls.len()];
                    let image = images::remote(url, cx).map(|thumbnail| match columns {
                        Some(columns) => self
                            .blurred(url, &thumbnail, columns)
                            .map(ImageSource::from)
                            .unwrap_or_else(|| ImageSource::from(thumbnail)),
                        None => ImageSource::from(thumbnail),
                    });
                    div()
                        .flex_none()
                        .w(px(width))
                        .h_full()
                        .overflow_hidden()
                        .rounded(px(RADIUS_LG))
                        .bg(tile_bg)
                        .when_some(image, |this, image| {
                            this.child(img(image).size_full().object_fit(ObjectFit::Fill))
                        })
                        .into_any_element()
                })
                .collect();
            wall = wall.child(
                div()
                    .absolute()
                    .top(px(row as f32 * pitch - height / 2.))
                    .left(px(shift - width))
                    .flex()
                    .gap_3()
                    .h(px(height))
                    .children(tiles),
            );
        }
        div()
            .absolute()
            .inset_0()
            .bg(p.surface_sunken)
            .child(wall)
            .into_any_element()
    }

    /// A thumbnail shrunk to `columns` pixels across.
    fn blurred(&self, url: &str, thumbnail: &Image, columns: u32) -> Option<Arc<RenderImage>> {
        let key = (url.to_owned(), columns);
        if let Some(cached) = self.blurred.borrow().get(&key) {
            return cached.clone();
        }
        let rows = (columns * 9 / 16).max(1);
        let shrunk = ::image::load_from_memory(thumbnail.bytes())
            .ok()
            .and_then(|decoded| {
                let small = ::image::imageops::resize(
                    &decoded.into_rgba8(),
                    columns,
                    rows,
                    ::image::imageops::FilterType::Triangle,
                );
                images::render_image(columns, rows, small.into_raw())
            });
        self.blurred.borrow_mut().insert(key, shrunk.clone());
        shrunk
    }
}

impl Render for AdminBrandingPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(config) = self.config.clone() else {
            return pending(cx);
        };
        let accents = FormSnapshot {
            dirty: self.accents_dirty(),
            saving: self.saving_accents,
            valid: true,
        };
        let splash = FormSnapshot {
            dirty: self.splash_dirty(),
            saving: self.saving_splash,
            valid: true,
        };
        self.accent_form
            .sync(accents, Self::save_accents, Self::discard_accents, cx);
        self.splash_form
            .sync(splash, Self::save_splash, Self::discard_splash, cx);
        frame(
            sections()
                .child(self.accent_settings(&config, cx))
                .child(self.backdrop_settings(&config, window, cx)),
            cx,
        )
    }
}

/// `LoginForm` with every method shown as visitors see it.
fn login_form(config: &AdminConfig, cx: &mut App) -> AnyElement {
    let p = cx.palette().clone();
    let oidc = config.oidc.enabled.then_some(&config.oidc);
    div()
        .flex()
        .flex_col()
        .child(heading(t("Sign in"), cx))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .when(config.passkey_enabled, |this| {
                    this.child(
                        Button::new("preview-passkey")
                            .secondary()
                            .large()
                            .full_width()
                            .icon("key-round")
                            .icon_size(16.)
                            .label(t("Continue with a passkey")),
                    )
                })
                .when_some(oidc, |this, oidc| {
                    this.child(oauth_button("preview-oidc", &oidc.display_name))
                }),
        )
        .when(config.passkey_enabled, |this| {
            this.child(
                div()
                    .mt_3()
                    .text_center()
                    .fs_sm()
                    .text_color(p.foreground_muted)
                    .child(t("Lost your passkey?")),
            )
        })
        .when(can_sign_up(config), |this| {
            this.child(
                div()
                    .mt_6()
                    .flex()
                    .justify_center()
                    .gap_1()
                    .fs_sm()
                    .text_color(p.foreground_muted)
                    .child(t("Don't have an account?"))
                    .child(
                        div()
                            .medium()
                            .text_color(p.foreground)
                            .child(t("Create one")),
                    ),
            )
        })
        .into_any_element()
}

/// `SignUpForm` with every open method shown.
fn sign_up_form(config: &AdminConfig, cx: &mut App) -> AnyElement {
    let p = cx.palette().clone();
    let passkey = config.open_registrations && config.passkey_enabled;
    let oidc = (config.oidc.enabled && config.oidc.allow_sign_up).then_some(&config.oidc);
    // The username field as it first renders: empty, showing its
    // placeholder.
    let username = div()
        .flex()
        .items_center()
        .gap_2()
        .w_full()
        .h(px(32.))
        .px_3()
        .rounded(px(RADIUS_LG))
        .border_1()
        .border_color(p.border)
        .bg(p.input)
        .fs_sm()
        .text_color(p.foreground_muted)
        .child(icon_sized("user", 16., p.foreground_muted))
        .child("alloy");
    div()
        .flex()
        .flex_col()
        .child(heading(t("Create your account"), cx))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_5()
                .when(passkey, |this| {
                    this.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_5()
                            .child(field(t("Username"), true, username, None, None, cx))
                            .child(
                                Button::new("preview-passkey-sign-up")
                                    .large()
                                    .full_width()
                                    .icon("key-round")
                                    .icon_size(16.)
                                    .label(t("Create account with passkey"))
                                    .trailing_icon("arrow-right"),
                            ),
                    )
                })
                .when(passkey && oidc.is_some(), |this| {
                    this.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(div().flex_1().child(separator(cx)))
                            .child(
                                div()
                                    .fs_xs()
                                    .medium()
                                    .text_color(p.foreground_muted)
                                    .child(t("or").to_uppercase()),
                            )
                            .child(div().flex_1().child(separator(cx))),
                    )
                })
                .when_some(oidc, |this, oidc| {
                    this.child(oauth_button("preview-oidc-sign-up", &oidc.display_name))
                }),
        )
        .child(
            div()
                .mt_6()
                .flex()
                .gap_1()
                .fs_sm()
                .text_color(p.foreground_muted)
                .child(t("Already have an account?"))
                .child(div().medium().text_color(p.foreground).child(t("Sign in"))),
        )
        .into_any_element()
}

fn heading(title: SharedString, cx: &App) -> Div {
    div()
        .mb_8()
        .fs_2xl()
        .semibold()
        .text_color(cx.palette().foreground)
        .child(title)
}

/// `OAuthButton`.
fn oauth_button(id: &'static str, display_name: &str) -> Button {
    Button::new(id)
        .secondary()
        .large()
        .full_width()
        .icon("user-key")
        .icon_size(16.)
        .label(tf(
            "Continue with {displayName}",
            &[("displayName", &display_name)],
        ))
}

/// `canSignUp`: passkeys with open registrations, or single sign-on that
/// creates accounts.
fn can_sign_up(config: &AdminConfig) -> bool {
    (config.open_registrations && config.passkey_enabled)
        || (config.oidc.enabled && config.oidc.allow_sign_up)
}

/// `setServerThemeAccents`: tints the Alloy theme, leaving the theme alone
/// when nothing changes.
fn set_server_accents(accents: &AccentColors, cx: &mut App) {
    let next = ServerAccents {
        light: accents.light.clone(),
        dark: accents.dark.clone(),
    };
    if cx.global::<AlloyTheme>().server_accents != next {
        AlloyTheme::update(cx, |theme| theme.server_accents = next);
    }
}

/// `defaultThemeAccent`: the Alloy theme's own accent.
fn default_accent(appearance: Appearance, cx: &App) -> String {
    let id = match appearance {
        Appearance::Light => DEFAULT_LIGHT,
        Appearance::Dark => DEFAULT_DARK,
    };
    let accent = cx
        .global::<AlloyTheme>()
        .variant(id, appearance)
        .colors
        .accent;
    color::parse(&accent).map(Rgba::hex).unwrap_or(accent)
}

/// `storedAccent`: Alloy's own accent is stored as none, so the server keeps
/// following it.
fn stored_accent(value: &str, cx: &App, appearance: Appearance) -> Option<String> {
    let default = default_accent(appearance, cx);
    color::parse(value)
        .map(Rgba::hex)
        .filter(|hex| *hex != default)
}

/// `accentLabel`.
fn accent_label(accents: &AccentColors, light_default: &str, dark_default: &str) -> String {
    if accents.light.is_none() && accents.dark.is_none() {
        return t("Alloy default").to_string();
    }
    format!(
        "{} / {}",
        accents.light.as_deref().unwrap_or(light_default),
        accents.dark.as_deref().unwrap_or(dark_default)
    )
}
