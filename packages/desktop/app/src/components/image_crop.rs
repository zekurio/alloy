//! The image crop dialog (`ImageCropDialog`): pan and zoom an image behind a
//! fixed frame, then crop it to the mode's output size and encode it in the
//! source's format (PNG and WebP stay themselves, everything else becomes
//! JPEG). The geometry follows `image-crop-utils.ts`.

use std::io::Cursor;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader};

use crate::components::feedback::{FeedbackLabels, FeedbackState, feedback_button};
use crate::i18n::t;
use crate::images;
use crate::theme::ActivePalette;
use crate::ui::controls::{Slider, Tone, callout};
use crate::ui::dialog::{self, ModalView};
use crate::ui::toast;
use crate::ui::{Button, RADIUS_MD, TextScale, icon_sized};

const MAX_ZOOM: f32 = 4.;
const PAN_AXIS_EPSILON: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CropMode {
    Avatar,
    Banner,
}

struct CropConfig {
    aspect: f32,
    label: &'static str,
    output: (u32, u32),
    /// The image must always fill the frame; otherwise the frame is a strip
    /// across the stage's full width.
    cover: bool,
    /// The stage's width over its height.
    stage_aspect: f32,
}

impl CropMode {
    fn config(self) -> CropConfig {
        match self {
            Self::Avatar => CropConfig {
                aspect: 1.,
                label: "Edit avatar",
                output: (512, 512),
                cover: true,
                stage_aspect: 4. / 3.,
            },
            Self::Banner => CropConfig {
                aspect: 4.,
                label: "Edit banner",
                output: (1500, 375),
                cover: false,
                stage_aspect: 16. / 9.,
            },
        }
    }
}

/// The encoded crop, ready to upload.
pub struct CroppedImage {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
}

type ApplyHandler = Rc<dyn Fn(CroppedImage, &mut Window, &mut App) -> Task<Result<(), String>>>;

struct Loaded {
    pixels: Arc<DynamicImage>,
    preview: Arc<RenderImage>,
    size: Size,
    output: ImageFormat,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Size {
    w: f32,
    h: f32,
}

#[derive(Clone, Copy, Debug)]
struct Frame {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    stage: Size,
}

#[derive(Clone, Copy)]
struct Drag {
    origin: Point<Pixels>,
    start: (f32, f32),
}

pub struct ImageCropDialog {
    mode: CropMode,
    source: Option<Result<Loaded, SharedString>>,
    /// None fits the image to the frame until the slider moves.
    zoom: Option<f32>,
    offset: (f32, f32),
    drag: Option<Drag>,
    state: FeedbackState,
    on_apply: ApplyHandler,
}

impl ImageCropDialog {
    /// Loads the image at `path` and opens the dialog over it. `on_apply`
    /// gets the encoded crop; the dialog closes once its task resolves to
    /// Ok and otherwise shows the error as a toast and stays open.
    pub fn open(
        path: PathBuf,
        mode: CropMode,
        on_apply: impl Fn(CroppedImage, &mut Window, &mut App) -> Task<Result<(), String>> + 'static,
        window: &mut Window,
        cx: &mut App,
    ) {
        let view = cx.new(|cx| {
            let load = cx.background_executor().spawn(async move { load(path) });
            cx.spawn(async move |this: WeakEntity<Self>, cx| {
                let result = load.await;
                this.update(cx, |this, cx| {
                    this.source = Some(match result {
                        Ok((pixels, rgba, output)) => {
                            let size = Size {
                                w: pixels.width() as f32,
                                h: pixels.height() as f32,
                            };
                            match images::render_image(pixels.width(), pixels.height(), rgba) {
                                Some(preview) => Ok(Loaded {
                                    pixels: Arc::new(pixels),
                                    preview,
                                    size,
                                    output,
                                }),
                                None => Err(t("Couldn't load image")),
                            }
                        }
                        Err(error) => {
                            log::warn!("Could not load the image to crop: {error:#}");
                            Err(t("Couldn't load image"))
                        }
                    });
                    cx.notify();
                })
                .ok();
            })
            .detach();
            Self {
                mode,
                source: None,
                zoom: None,
                offset: (0., 0.),
                drag: None,
                state: FeedbackState::Idle,
                on_apply: Rc::new(on_apply),
            }
        });
        dialog::open(view, window, cx);
    }

    fn loaded(&self) -> Option<&Loaded> {
        self.source.as_ref().and_then(|source| source.as_ref().ok())
    }

    /// The stage fills the dialog body up to 560px, at the mode's aspect.
    fn stage(&self, window: &Window) -> Size {
        let viewport = window.viewport_size().width.as_f32();
        let w = (viewport.min(640.) - 24. - 48. - 2.).clamp(1., 560.);
        Size {
            w,
            h: w / self.mode.config().stage_aspect,
        }
    }

    /// The frame, the zoom range, the zoom, and the image box at that zoom.
    fn geometry(&self, image: Size, stage: Size) -> (Frame, f32, f32, Size) {
        let config = self.mode.config();
        let contained = image_box(image, stage, 1.);
        let frame = crop_frame(stage, config.aspect, !config.cover, contained);
        let minimum = if config.cover {
            (frame.w / contained.w)
                .max(frame.h / contained.h)
                .clamp(0., 1.)
        } else {
            1.
        };
        let zoom = self.zoom.unwrap_or(minimum).clamp(minimum, MAX_ZOOM);
        (frame, minimum, zoom, image_box(image, stage, zoom))
    }

    fn busy(&self) -> bool {
        self.state == FeedbackState::Pending
    }

    fn set_zoom(&mut self, value: f32, window: &Window, cx: &mut Context<Self>) {
        let Some(image) = self.loaded().map(|loaded| loaded.size) else {
            return;
        };
        let stage = self.stage(window);
        let (_, minimum, _, _) = self.geometry(image, stage);
        self.zoom = Some(value.clamp(minimum, MAX_ZOOM));
        let (frame, _, _, image_box) = self.geometry(image, stage);
        self.offset = clamp_offset(self.offset, frame, image_box);
        cx.notify();
    }

    fn drag_to(&mut self, position: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let (Some(drag), Some(image)) = (self.drag, self.loaded().map(|loaded| loaded.size)) else {
            return;
        };
        let (frame, _, _, image_box) = self.geometry(image, self.stage(window));
        let next = (
            drag.start.0 + (position.x - drag.origin.x).as_f32(),
            drag.start.1 + (position.y - drag.origin.y).as_f32(),
        );
        self.offset = clamp_offset(next, frame, image_box);
        cx.notify();
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.busy() {
            dialog::close(cx.entity_id(), window, cx);
        }
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(loaded) = self.loaded() else { return };
        let stage = self.stage(window);
        let (frame, _, _, image_box) = self.geometry(loaded.size, stage);
        let offset = clamp_offset(self.offset, frame, image_box);
        let (left, top) = placement(stage, image_box, offset);
        let scale = loaded.size.w / image_box.w;
        let region = (
            (frame.x - left) * scale,
            (frame.y - top) * scale,
            frame.w * scale,
            frame.h * scale,
        );
        let pixels = loaded.pixels.clone();
        let format = loaded.output;
        let output = self.mode.config().output;
        self.state = FeedbackState::Pending;
        cx.notify();
        let crop = cx
            .background_executor()
            .spawn(async move { crop(&pixels, region, output, format) });
        cx.spawn_in(window, async move |this, cx| {
            let result = match crop.await {
                Ok(image) => {
                    let upload =
                        this.update_in(cx, |this, window, cx| (this.on_apply)(image, window, cx));
                    match upload {
                        Ok(task) => task.await,
                        Err(_) => return,
                    }
                }
                Err(error) => {
                    log::warn!("Could not crop the image: {error:#}");
                    Err(t("Couldn't crop image").to_string())
                }
            };
            this.update_in(cx, |this, window, cx| match result {
                Ok(()) => dialog::close(cx.entity_id(), window, cx),
                Err(message) => {
                    this.state = FeedbackState::Error;
                    toast::error(message, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn render_stage(&self, stage: Size, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette();
        let base = div()
            .id("crop-stage")
            .relative()
            .flex_none()
            .w(px(stage.w))
            .h(px(stage.h))
            .mx_auto()
            .overflow_hidden()
            .rounded(px(RADIUS_MD))
            .bg(p.surface_sunken);
        let Some(loaded) = self.loaded() else {
            return base
                .flex()
                .items_center()
                .justify_center()
                .child(icon_sized("image", 32., p.foreground_faint))
                .into_any_element();
        };
        let (frame, _, _, image_box) = self.geometry(loaded.size, stage);
        let offset = clamp_offset(self.offset, frame, image_box);
        let (left, top) = placement(stage, image_box, offset);
        let picture = |x: f32, y: f32| {
            img(loaded.preview.clone())
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(image_box.w))
                .h(px(image_box.h))
                .object_fit(ObjectFit::Fill)
        };
        let dragging = self.drag.is_some();
        let entity = cx.entity().downgrade();
        base.cursor_grab()
            .when(dragging, |this| this.cursor_grabbing())
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .opacity(0.45)
                    .child(picture(left, top)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(frame.x))
                    .top(px(frame.y))
                    .w(px(frame.w))
                    .h(px(frame.h))
                    .overflow_hidden()
                    .child(picture(left - frame.x, top - frame.y))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .border(px(3.))
                            .border_color(p.accent),
                    ),
            )
            .when(!self.busy(), |this| {
                this.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.drag = Some(Drag {
                            origin: event.position,
                            start: offset,
                        });
                        cx.notify();
                    }),
                )
            })
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        if !dragging {
                            return;
                        }
                        // While dragging, follow the pointer anywhere in the
                        // window, as pointer capture does.
                        let moved = entity.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble {
                                moved
                                    .update(cx, |this, cx| this.drag_to(event.position, window, cx))
                                    .ok();
                            }
                        });
                        let released = entity.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                released
                                    .update(cx, |this, cx| {
                                        this.drag = None;
                                        cx.notify();
                                    })
                                    .ok();
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }
}

impl ModalView for ImageCropDialog {
    /// Closing mid-apply would drop the outcome, a failure included.
    fn request_dismiss(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.busy()
    }
}

impl Render for ImageCropDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.palette().clone();
        let stage = self.stage(window);
        let busy = self.busy();
        let geometry = self
            .loaded()
            .map(|loaded| (loaded.size, self.geometry(loaded.size, stage)));
        let covered = geometry.is_some_and(|(_, (frame, _, _, image_box))| {
            let offset = clamp_offset(self.offset, frame, image_box);
            let (left, top) = placement(stage, image_box, offset);
            let epsilon = 0.01;
            left <= frame.x + epsilon
                && top <= frame.y + epsilon
                && left + image_box.w >= frame.x + frame.w - epsilon
                && top + image_box.h >= frame.y + frame.h - epsilon
        });
        let (minimum, zoom) =
            geometry.map_or((1., 1.), |(_, (_, minimum, zoom, _))| (minimum, zoom));
        // An image that won't load leaves the stage empty; this says why.
        let load_error = match &self.source {
            Some(Err(message)) => Some(message.clone()),
            _ => None,
        };
        let entity = cx.entity().downgrade();
        dialog::panel_secondary(640., cx)
            .max_h(window.viewport_size().height - px(24.))
            .child(dialog::header(t(self.mode.config().label), None, cx))
            .child(
                dialog::body()
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .gap(px(24.))
                    .py(px(24.))
                    .child(self.render_stage(stage, cx))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(icon_sized("minus", 16., p.foreground_faint))
                            .child(
                                div().flex_1().child(
                                    Slider::new("crop-zoom", zoom)
                                        .range(minimum, MAX_ZOOM)
                                        .step(0.01)
                                        .disabled(geometry.is_none() || busy)
                                        .on_change(move |value, window, cx| {
                                            entity
                                                .update(cx, |this, cx| {
                                                    this.set_zoom(value, window, cx)
                                                })
                                                .ok();
                                        }),
                                ),
                            )
                            .child(icon_sized("plus", 16., p.foreground_faint)),
                    )
                    .when_some(load_error, |this, error| {
                        this.child(callout(Tone::Danger, Some("circle-alert"), error, cx).fs_xs())
                    }),
            )
            .child(
                dialog::footer()
                    .child(
                        Button::new("crop-cancel")
                            .ghost()
                            .small()
                            .label(t("Cancel"))
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx))),
                    )
                    .child(
                        feedback_button(
                            Button::new("crop-apply").primary().small(),
                            self.state,
                            FeedbackLabels::new(t("Apply"))
                                .pending(t("Applying..."))
                                .error(t("Try again")),
                        )
                        .disabled(!covered || busy)
                        .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx))),
                    ),
            )
    }
}

/// Decodes the file upright, as browsers draw it, and picks the format the
/// crop is saved in (`preferredOutputType`).
fn load(path: PathBuf) -> anyhow::Result<(DynamicImage, Vec<u8>, ImageFormat)> {
    let bytes = std::fs::read(&path)?;
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let output = match reader.format() {
        Some(ImageFormat::Png) => ImageFormat::Png,
        Some(ImageFormat::WebP) => ImageFormat::WebP,
        _ => ImageFormat::Jpeg,
    };
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    let rgba = image.to_rgba8().into_raw();
    Ok((image, rgba, output))
}

fn crop(
    image: &DynamicImage,
    (x, y, w, h): (f32, f32, f32, f32),
    (out_w, out_h): (u32, u32),
    format: ImageFormat,
) -> anyhow::Result<CroppedImage> {
    let x = x.round().max(0.) as u32;
    let y = y.round().max(0.) as u32;
    let w = (w.round() as u32).clamp(1, image.width().saturating_sub(x).max(1));
    let h = (h.round() as u32).clamp(1, image.height().saturating_sub(y).max(1));
    let cropped = image.crop_imm(x, y, w, h).resize_exact(
        out_w,
        out_h,
        image::imageops::FilterType::Lanczos3,
    );
    let mut bytes = Vec::new();
    let mime = match format {
        ImageFormat::Png => {
            cropped.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)?;
            "image/png"
        }
        ImageFormat::WebP => {
            image::codecs::webp::WebPEncoder::new_lossless(&mut bytes).encode(
                cropped.to_rgba8().as_raw(),
                out_w,
                out_h,
                image::ExtendedColorType::Rgba8,
            )?;
            "image/webp"
        }
        _ => {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 92)
                .encode_image(&DynamicImage::ImageRgb8(cropped.to_rgb8()))?;
            "image/jpeg"
        }
    };
    Ok(CroppedImage { bytes, mime })
}

fn image_box(image: Size, stage: Size, zoom: f32) -> Size {
    let base = (stage.w / image.w).min(stage.h / image.h);
    Size {
        w: image.w * base * zoom,
        h: image.h * base * zoom,
    }
}

fn crop_frame(stage: Size, aspect: f32, strip: bool, contained: Size) -> Frame {
    let max_w = if strip { stage.w } else { stage.h * 0.78 }.min(contained.w);
    let max_h = if strip {
        stage.h * 0.54
    } else {
        stage.h * 0.78
    }
    .min(contained.h);
    let mut w = stage.w.min(max_w);
    let mut h = w / aspect;
    if h > max_h {
        h = max_h;
        w = h * aspect;
    }
    Frame {
        x: (stage.w - w) / 2.,
        y: (stage.h - h) / 2.,
        w,
        h,
        stage,
    }
}

fn clamp_offset((x, y): (f32, f32), frame: Frame, image_box: Size) -> (f32, f32) {
    let center_x = frame.stage.w / 2.;
    let center_y = frame.stage.h / 2.;
    (
        clamp_range(
            x,
            frame.x + frame.w - center_x - image_box.w / 2.,
            frame.x - center_x + image_box.w / 2.,
        ),
        clamp_range(
            y,
            frame.y + frame.h - center_y - image_box.h / 2.,
            frame.y - center_y + image_box.h / 2.,
        ),
    )
}

fn clamp_range(value: f32, min: f32, max: f32) -> f32 {
    if min > max || max - min <= PAN_AXIS_EPSILON {
        (min + max) / 2.
    } else {
        value.clamp(min, max)
    }
}

/// The image's top-left corner in the stage.
fn placement(stage: Size, image_box: Size, (x, y): (f32, f32)) -> (f32, f32) {
    (
        (stage.w - image_box.w) / 2. + x,
        (stage.h - image_box.h) / 2. + y,
    )
}
