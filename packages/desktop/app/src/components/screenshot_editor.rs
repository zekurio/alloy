//! The screenshot editor (`ScreenshotEditor`, `screenshot-edit.ts`,
//! `useScreenshotHistory`, `ImageZoomControls`): rotate, flip, and crop a
//! still, with undo and redo. The preview and the PNG export run the same
//! transform, and crop coordinates refer to the rotated image.

use std::io::Cursor;
use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use image::RgbaImage;

use crate::api::UploadLimits;
use crate::app::AppState;
use crate::format;
use crate::i18n::{t, tf};
use crate::theme::ActivePalette;
use crate::ui::controls::Slider;
use crate::ui::menu::{Menu, MenuEntry, Popup};
use crate::ui::{Button, ButtonSize, RADIUS_LG, RADIUS_MD, RADIUS_SM, TextScale, icon};

/// The preview's longest side (the web canvas draws at 1600px).
const PREVIEW_MAX: u32 = 1_600;
const ZOOM_MIN: f32 = 1.;
const ZOOM_MAX: f32 = 4.;
/// The crop's edge grips are 12px deep and its corner grips 20px square.
const EDGE_GRIP: f32 = 12.;
const CORNER_GRIP: f32 = 20.;

/// A crop in fractions of the rotated image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Crop {
    const FULL: Crop = Crop {
        x: 0.,
        y: 0.,
        width: 1.,
        height: 1.,
    };

    /// `isFullScreenshotCrop`.
    fn is_full(&self) -> bool {
        *self == Self::FULL
    }

    /// `canMoveScreenshotCropAt`.
    fn can_move_at(&self, x: f64, y: f64) -> bool {
        !self.is_full()
            && x >= self.x
            && x <= self.x + self.width
            && y >= self.y
            && y <= self.y + self.height
    }
}

/// `ScreenshotEdit`: the rotation in degrees (-180..180), the flips, and the
/// crop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenshotEdit {
    pub rotation: i32,
    pub flip_x: bool,
    pub flip_y: bool,
    pub crop: Crop,
}

impl Default for ScreenshotEdit {
    fn default() -> Self {
        Self {
            rotation: 0,
            flip_x: false,
            flip_y: false,
            crop: Crop::FULL,
        }
    }
}

impl ScreenshotEdit {
    /// Whether the edit leaves the image as it is.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// `fitScreenshotCrop`: the largest crop of `ratio` (width over height, in
/// pixels) inside `crop`, keeping its center.
fn fit_crop(crop: Crop, dimensions: (f64, f64), ratio: Option<f64>) -> Crop {
    let Some(ratio) = ratio else { return crop };
    let normalized = ratio * dimensions.1 / dimensions.0;
    let width = crop.width.min(crop.height * normalized);
    let height = width / normalized;
    Crop {
        x: crop.x + (crop.width - width) / 2.,
        y: crop.y + (crop.height - height) / 2.,
        width,
        height,
    }
}

/// `moveScreenshotCrop`: moves the crop without letting it leave the image.
fn move_crop(crop: Crop, dx: f64, dy: f64) -> Crop {
    Crop {
        x: (crop.x + dx).min(1. - crop.width).max(0.),
        y: (crop.y + dy).min(1. - crop.height).max(0.),
        ..crop
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CropHandle {
    N,
    S,
    E,
    W,
    Ne,
    Nw,
    Se,
    Sw,
}

impl CropHandle {
    /// -1, 0, or 1 along x and y: which edges the handle drags.
    fn axes(self) -> (f64, f64) {
        match self {
            Self::N => (0., -1.),
            Self::S => (0., 1.),
            Self::E => (1., 0.),
            Self::W => (-1., 0.),
            Self::Ne => (1., -1.),
            Self::Nw => (-1., -1.),
            Self::Se => (1., 1.),
            Self::Sw => (-1., 1.),
        }
    }
}

/// `resizeScreenshotCrop`: resizes from an edge or corner, keeping the
/// opposite edge or corner fixed.
fn resize_crop(
    crop: Crop,
    handle: CropHandle,
    dx: f64,
    dy: f64,
    dimensions: (f64, f64),
    ratio: Option<f64>,
) -> Crop {
    let (horizontal, vertical) = handle.axes();
    let anchor_x = crop.x + crop.width * (1. - horizontal) / 2.;
    let anchor_y = crop.y + crop.height * (1. - vertical) / 2.;
    let max_width = if horizontal > 0. {
        1. - anchor_x
    } else if horizontal < 0. {
        anchor_x
    } else {
        2. * anchor_x.min(1. - anchor_x)
    };
    let max_height = if vertical > 0. {
        1. - anchor_y
    } else if vertical < 0. {
        anchor_y
    } else {
        2. * anchor_y.min(1. - anchor_y)
    };
    let mut width = (crop.width + horizontal * dx).max(0.01);
    let mut height = (crop.height + vertical * dy).max(0.01);
    match ratio {
        Some(ratio) => {
            let normalized = ratio * dimensions.1 / dimensions.0;
            if horizontal != 0. && (vertical == 0. || dx.abs() >= (dy * normalized).abs()) {
                height = width / normalized;
            } else {
                width = height * normalized;
            }
            let scale = 1f64.min(max_width / width).min(max_height / height);
            width *= scale;
            height *= scale;
        }
        None => {
            width = width.min(max_width);
            height = height.min(max_height);
        }
    }
    Crop {
        x: anchor_x - width * (1. - horizontal) / 2.,
        y: anchor_y - height * (1. - vertical) / 2.,
        width,
        height,
    }
}

/// `screenshotDimensions`: the size of the image rotated by `rotation`.
fn rotated_dimensions(width: u32, height: u32, rotation: i32) -> (u32, u32) {
    let angle = (rotation as f64).to_radians();
    let (width, height) = (width as f64, height as f64);
    let (sin, cos) = (angle.sin().abs(), angle.cos().abs());
    (
        (width * cos + height * sin - 1e-8).ceil().max(1.) as u32,
        (width * sin + height * cos - 1e-8).ceil().max(1.) as u32,
    )
}

/// The crop aspect ratios the picker offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AspectRatio {
    Free,
    Original,
    Ratio(u32, u32),
}

const ASPECT_RATIOS: [AspectRatio; 10] = [
    AspectRatio::Free,
    AspectRatio::Original,
    AspectRatio::Ratio(1, 1),
    AspectRatio::Ratio(16, 9),
    AspectRatio::Ratio(4, 3),
    AspectRatio::Ratio(3, 2),
    AspectRatio::Ratio(21, 9),
    AspectRatio::Ratio(9, 16),
    AspectRatio::Ratio(3, 4),
    AspectRatio::Ratio(2, 3),
];

impl AspectRatio {
    fn label(self) -> SharedString {
        match self {
            Self::Free => t("Free"),
            Self::Original => t("Original"),
            Self::Ratio(1, 1) => t("Square"),
            Self::Ratio(width, height) => format!("{width}:{height}").into(),
        }
    }

    /// Width over height in pixels, or None for a free crop
    /// (`aspectRatioValue`).
    fn value(self, image: Option<(u32, u32)>) -> Option<f64> {
        match self {
            Self::Free => None,
            Self::Original => image.map(|(width, height)| width as f64 / height as f64),
            Self::Ratio(width, height) => Some(width as f64 / height as f64),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Snapshot {
    edit: ScreenshotEdit,
    aspect: AspectRatio,
}

/// `useScreenshotHistory`: undo and redo over committed snapshots. A drag
/// previews many snapshots and commits them as one step.
struct History {
    past: Vec<Snapshot>,
    present: Snapshot,
    future: Vec<Snapshot>,
    /// Where the running preview started, until it commits.
    start: Option<Snapshot>,
}

impl History {
    fn new() -> Self {
        Self {
            past: Vec::new(),
            present: Snapshot {
                edit: ScreenshotEdit::default(),
                aspect: AspectRatio::Free,
            },
            future: Vec::new(),
            start: None,
        }
    }

    fn preview(&mut self, snapshot: Snapshot) {
        if self.present != snapshot {
            self.start.get_or_insert(self.present);
            self.present = snapshot;
        }
    }

    fn commit(&mut self) {
        if let Some(start) = self.start.take()
            && start != self.present
        {
            self.past.push(start);
            self.future.clear();
        }
    }

    fn change(&mut self, snapshot: Snapshot) {
        self.commit();
        if self.present != snapshot {
            self.past.push(self.present);
            self.present = snapshot;
            self.future.clear();
        }
    }

    fn undo(&mut self) {
        self.commit();
        if let Some(previous) = self.past.pop() {
            self.future.insert(0, self.present);
            self.present = previous;
        }
    }

    fn redo(&mut self) {
        self.commit();
        if !self.future.is_empty() {
            let following = self.future.remove(0);
            self.past.push(self.present);
            self.present = following;
        }
    }

    fn can_undo(&self) -> bool {
        !self.past.is_empty() || self.start.is_some_and(|start| start != self.present)
    }

    fn can_redo(&self) -> bool {
        !self.future.is_empty() && self.start.is_none()
    }
}

enum Source {
    Loading,
    Ready {
        /// The decoded image, for the export.
        full: Arc<RgbaImage>,
        /// A copy at most PREVIEW_MAX on its longest side, for the preview.
        small: Arc<RgbaImage>,
    },
    Failed,
}

/// What the preview shows: the rotation and the flips.
type PreviewKey = (i32, bool, bool);

#[derive(Clone, Copy)]
enum Drag {
    Create {
        start: (f64, f64),
    },
    Move {
        start: (f64, f64),
        crop: Crop,
    },
    Resize {
        handle: CropHandle,
        start: (f64, f64),
        crop: Crop,
    },
    Pan {
        origin: Point<Pixels>,
        offset: Point<Pixels>,
    },
}

pub struct ScreenshotEditor {
    source: Source,
    history: History,
    cropping: bool,
    zoom: f32,
    /// How far the zoomed image is panned from the center.
    offset: Point<Pixels>,
    drag: Option<Drag>,
    viewport: Bounds<Pixels>,
    preview: Option<(PreviewKey, Arc<RenderImage>)>,
    /// Replaced previews, freed from the atlas on the next frame.
    stale: Vec<Arc<RenderImage>>,
    rendering: bool,
    ratio_menu: Popup,
    disabled: bool,
    focus: FocusHandle,
    _tasks: Vec<Task<()>>,
}

impl ScreenshotEditor {
    /// An editor for the image `load` resolves to (the encoded file).
    pub fn new(
        load: impl Future<Output = Result<Vec<u8>>> + 'static,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let task = cx.spawn(async move |this, cx| {
            let decoded = match load.await {
                Ok(bytes) => {
                    cx.background_executor()
                        .spawn(async move { decode(&bytes) })
                        .await
                }
                Err(error) => Err(error),
            };
            this.update(cx, |this, cx| {
                this.source = match decoded {
                    Ok((full, small)) => Source::Ready {
                        full: Arc::new(full),
                        small: Arc::new(small),
                    },
                    Err(error) => {
                        log::warn!("[screenshot-editor] Failed to open image: {error:#}");
                        Source::Failed
                    }
                };
                this.update_preview(cx);
                cx.notify();
            })
            .ok();
        });
        Self {
            source: Source::Loading,
            history: History::new(),
            cropping: false,
            zoom: 1.,
            offset: Point::default(),
            drag: None,
            viewport: Bounds::default(),
            preview: None,
            stale: Vec::new(),
            rendering: false,
            ratio_menu: Popup::default(),
            disabled,
            focus: cx.focus_handle(),
            _tasks: vec![task],
        }
    }

    pub fn edit(&self) -> ScreenshotEdit {
        self.history.present.edit
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        if self.disabled != disabled {
            self.disabled = disabled;
            cx.notify();
        }
    }

    /// The edited image as a PNG (`exportScreenshot`), checked against the
    /// server's screenshot limits.
    pub fn export(&self, cx: &mut Context<Self>) -> Task<Result<Vec<u8>>> {
        let Source::Ready { full, .. } = &self.source else {
            return Task::ready(Err(anyhow!(t("Couldn't open image"))));
        };
        let full = full.clone();
        let edit = self.edit();
        let limits = upload_limits(cx);
        cx.spawn(async move |_, cx| {
            let (width, height) = rotated_dimensions(full.width(), full.height(), edit.rotation);
            if let Some(limits) = &limits
                && width as u64 * height as u64 > limits.screenshot_max_pixels
            {
                bail!(t("Rotated image dimensions are too large"));
            }
            let png = cx
                .background_executor()
                .spawn(async move { export_png(&full, edit) })
                .await?;
            if let Some(limits) = &limits
                && png.len() as u64 > limits.screenshot_max_bytes
            {
                bail!(tf(
                    "Screenshot exceeds {limit}",
                    &[("limit", &format::bytes(limits.screenshot_max_bytes))]
                ));
            }
            Ok(png)
        })
    }

    fn image_size(&self) -> Option<(u32, u32)> {
        match &self.source {
            Source::Ready { full, .. } => Some((full.width(), full.height())),
            _ => None,
        }
    }

    fn unavailable(&self) -> bool {
        self.disabled || self.image_size().is_none()
    }

    /// The rotated image's size, or 16×9 until it loads.
    fn dimensions(&self, rotation: i32) -> (f64, f64) {
        match self.image_size() {
            Some((width, height)) => {
                let (width, height) = rotated_dimensions(width, height, rotation);
                (width as f64, height as f64)
            }
            None => (16., 9.),
        }
    }

    fn ratio(&self) -> Option<f64> {
        self.history.present.aspect.value(self.image_size())
    }

    fn apply(&mut self, edit: ScreenshotEdit, preview: bool, cx: &mut Context<Self>) {
        let snapshot = Snapshot {
            edit,
            aspect: self.history.present.aspect,
        };
        if preview {
            self.history.preview(snapshot);
        } else {
            self.history.change(snapshot);
        }
        self.update_preview(cx);
        cx.notify();
    }

    /// A rotation or flip, which resets the crop to the largest one of the
    /// current ratio.
    fn transform(
        &mut self,
        change: impl FnOnce(&mut ScreenshotEdit),
        preview: bool,
        cx: &mut Context<Self>,
    ) {
        let mut next = self.edit();
        change(&mut next);
        next.crop = fit_crop(Crop::FULL, self.dimensions(next.rotation), self.ratio());
        self.apply(next, preview, cx);
    }

    /// Rotate left or right by a quarter turn, wrapping into -180..180.
    fn rotate(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.transform(
            |edit| edit.rotation = (edit.rotation + delta + 540).rem_euclid(360) - 180,
            false,
            cx,
        );
    }

    fn commit(&mut self, cx: &mut Context<Self>) {
        self.history.commit();
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        self.history.undo();
        self.update_preview(cx);
        cx.notify();
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        self.history.redo();
        self.update_preview(cx);
        cx.notify();
    }

    fn set_aspect(&mut self, aspect: AspectRatio, cx: &mut Context<Self>) {
        if self.image_size().is_none() {
            return;
        }
        self.cropping = true;
        let mut edit = self.edit();
        edit.crop = fit_crop(
            Crop::FULL,
            self.dimensions(edit.rotation),
            aspect.value(self.image_size()),
        );
        self.history.change(Snapshot { edit, aspect });
        cx.notify();
    }

    fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        self.offset = Point::default();
        cx.notify();
    }

    /// The image box at zoom 1: as large as fits the viewport.
    fn fitted_size(&self) -> Size<Pixels> {
        let (width, height) = self.dimensions(self.edit().rotation);
        let aspect = (width / height) as f32;
        let viewport = self.viewport.size;
        let fit_width = viewport.width.min(viewport.height * aspect);
        size(fit_width, fit_width / aspect)
    }

    /// The image box as drawn, in window coordinates.
    fn content_bounds(&self) -> Bounds<Pixels> {
        let fitted = self.fitted_size();
        let scaled = size(fitted.width * self.zoom, fitted.height * self.zoom);
        let center = self.viewport.center() + self.offset;
        Bounds::new(
            point(center.x - scaled.width / 2., center.y - scaled.height / 2.),
            scaled,
        )
    }

    /// The farthest the zoomed image may pan from the center.
    fn max_offset(&self, zoom: f32) -> Point<Pixels> {
        let fitted = self.fitted_size();
        point(
            ((fitted.width * zoom - self.viewport.size.width) / 2.).max(px(0.)),
            ((fitted.height * zoom - self.viewport.size.height) / 2.).max(px(0.)),
        )
    }

    fn clamp_offset(&self, offset: Point<Pixels>, zoom: f32) -> Point<Pixels> {
        let max = self.max_offset(zoom);
        point(offset.x.clamp(-max.x, max.x), offset.y.clamp(-max.y, max.y))
    }

    /// The pointer as a fraction of the image box, clamped to 0..1.
    fn fraction(&self, position: Point<Pixels>) -> (f64, f64) {
        let bounds = self.content_bounds();
        let width = f32::from(bounds.size.width).max(1.);
        let height = f32::from(bounds.size.height).max(1.);
        (
            (f32::from(position.x - bounds.origin.x) / width).clamp(0., 1.) as f64,
            (f32::from(position.y - bounds.origin.y) / height).clamp(0., 1.) as f64,
        )
    }

    /// The crop grip under the pointer, if any.
    fn handle_at(&self, position: Point<Pixels>) -> Option<CropHandle> {
        let bounds = self.content_bounds();
        let crop = self.edit().crop;
        let left = f32::from(bounds.origin.x) + crop.x as f32 * f32::from(bounds.size.width);
        let top = f32::from(bounds.origin.y) + crop.y as f32 * f32::from(bounds.size.height);
        let width = crop.width as f32 * f32::from(bounds.size.width);
        let height = crop.height as f32 * f32::from(bounds.size.height);
        let x = f32::from(position.x) - left;
        let y = f32::from(position.y) - top;
        if x < 0. || y < 0. || x > width || y > height {
            return None;
        }
        let near_left = x <= CORNER_GRIP;
        let near_right = x >= width - CORNER_GRIP;
        let near_top = y <= CORNER_GRIP;
        let near_bottom = y >= height - CORNER_GRIP;
        match (near_top, near_bottom, near_left, near_right) {
            (true, _, true, _) => return Some(CropHandle::Nw),
            (true, _, _, true) => return Some(CropHandle::Ne),
            (_, true, true, _) => return Some(CropHandle::Sw),
            (_, true, _, true) => return Some(CropHandle::Se),
            _ => {}
        }
        let inside_x = x >= EDGE_GRIP && x <= width - EDGE_GRIP;
        let inside_y = y >= EDGE_GRIP && y <= height - EDGE_GRIP;
        if inside_x && y <= EDGE_GRIP {
            Some(CropHandle::N)
        } else if inside_x && y >= height - EDGE_GRIP {
            Some(CropHandle::S)
        } else if inside_y && x >= width - EDGE_GRIP {
            Some(CropHandle::E)
        } else if inside_y && x <= EDGE_GRIP {
            Some(CropHandle::W)
        } else {
            None
        }
    }

    fn pointer_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
        if self.unavailable() {
            return;
        }
        let inside = self.content_bounds().contains(&event.position);
        if self.cropping && event.button == MouseButton::Left && inside {
            let start = self.fraction(event.position);
            let crop = self.edit().crop;
            self.drag = Some(match self.handle_at(event.position) {
                Some(handle) => Drag::Resize {
                    handle,
                    start,
                    crop,
                },
                None if crop.can_move_at(start.0, start.1) => Drag::Move { start, crop },
                None => Drag::Create { start },
            });
        } else if self.zoom > 1.
            && (!self.cropping || event.button == MouseButton::Middle)
            && matches!(event.button, MouseButton::Left | MouseButton::Middle)
        {
            self.drag = Some(Drag::Pan {
                origin: event.position,
                offset: self.offset,
            });
        }
        cx.notify();
    }

    fn pointer_move(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else { return };
        if self.disabled {
            return;
        }
        let dimensions = self.dimensions(self.edit().rotation);
        let ratio = self.ratio();
        let (x, y) = self.fraction(position);
        let crop = match drag {
            Drag::Pan { origin, offset } => {
                self.offset = self.clamp_offset(offset + (position - origin), self.zoom);
                cx.notify();
                return;
            }
            Drag::Resize {
                handle,
                start,
                crop,
            } => resize_crop(crop, handle, x - start.0, y - start.1, dimensions, ratio),
            Drag::Move { start, crop } => move_crop(crop, x - start.0, y - start.1),
            Drag::Create { start } => {
                if (x - start.0).abs() < 0.01 || (y - start.1).abs() < 0.01 {
                    return;
                }
                let mut crop = fit_crop(
                    Crop {
                        x: x.min(start.0),
                        y: y.min(start.1),
                        width: (x - start.0).abs(),
                        height: (y - start.1).abs(),
                    },
                    dimensions,
                    ratio,
                );
                crop.x = if x < start.0 {
                    start.0 - crop.width
                } else {
                    start.0
                };
                crop.y = if y < start.1 {
                    start.1 - crop.height
                } else {
                    start.1
                };
                crop
            }
        };
        let edit = ScreenshotEdit {
            crop,
            ..self.edit()
        };
        self.apply(edit, true, cx);
    }

    fn pointer_up(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.commit(cx);
        }
    }

    /// Ctrl+wheel zooms toward the pointer (`zoomAtPoint`).
    fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if self.unavailable() || !event.modifiers.control {
            return;
        }
        let delta = f32::from(event.delta.pixel_delta(px(20.)).y);
        let target = (self.zoom * (delta * 0.01).exp()).clamp(ZOOM_MIN, ZOOM_MAX);
        let factor = target / self.zoom;
        let from_center = event.position - self.viewport.center();
        let offset = point(
            from_center.x - (from_center.x - self.offset.x) * factor,
            from_center.y - (from_center.y - self.offset.y) * factor,
        );
        self.offset = self.clamp_offset(offset, target);
        self.zoom = target;
        // A pinch-style zoom ends any drag in progress.
        if self.drag.take().is_some() {
            self.history.commit();
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if self.unavailable() {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if (modifiers.control || modifiers.platform) && !modifiers.alt {
            match key {
                "y" => self.redo(cx),
                "z" if modifiers.shift => self.redo(cx),
                "z" => self.undo(cx),
                _ => return,
            }
            cx.stop_propagation();
            return;
        }
        // Arrow keys move the crop by 1% of the image; with Shift they resize
        // it from the bottom-right corner, like dragging that handle.
        if !self.cropping {
            return;
        }
        let (dx, dy) = match key {
            "left" => (-0.01, 0.),
            "right" => (0.01, 0.),
            "up" => (0., -0.01),
            "down" => (0., 0.01),
            _ => return,
        };
        let edit = self.edit();
        let crop = if modifiers.shift {
            resize_crop(
                edit.crop,
                CropHandle::Se,
                dx,
                dy,
                self.dimensions(edit.rotation),
                self.ratio(),
            )
        } else {
            move_crop(edit.crop, dx, dy)
        };
        self.apply(ScreenshotEdit { crop, ..edit }, true, cx);
        cx.stop_propagation();
    }

    /// Renders the preview for the current rotation and flips in the
    /// background, one render at a time.
    fn update_preview(&mut self, cx: &mut Context<Self>) {
        let Source::Ready { small, .. } = &self.source else {
            return;
        };
        let edit = self.edit();
        let key = (edit.rotation, edit.flip_x, edit.flip_y);
        if self.rendering
            || self
                .preview
                .as_ref()
                .is_some_and(|(shown, _)| *shown == key)
        {
            return;
        }
        self.rendering = true;
        let small = small.clone();
        let task = cx.spawn(async move |this, cx| {
            let image = cx
                .background_executor()
                .spawn(async move {
                    let image = transform(&small, key.0, key.1, key.2);
                    crate::images::render_image(image.width(), image.height(), image.into_raw())
                })
                .await;
            this.update(cx, |this, cx| {
                this.rendering = false;
                if let Some(image) = image
                    && let Some((_, old)) = this.preview.replace((key, image))
                {
                    this.stale.push(old);
                }
                this._tasks.retain(|task| !task.is_ready());
                this.update_preview(cx);
                cx.notify();
            })
            .ok();
        });
        self._tasks.push(task);
    }

    fn tools(&self, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        let edit = self.edit();
        let unavailable = self.unavailable();
        let tool = |id: &'static str,
                    label: SharedString,
                    icon_name: &'static str,
                    pressed: bool,
                    action: fn(&mut Self, &mut Context<Self>),
                    cx: &mut Context<Self>| {
            let (fg, bg, hover_bg) = if pressed {
                (p.accent, p.accent_soft, p.accent_soft)
            } else {
                (p.foreground_muted, transparent_black(), p.surface_raised)
            };
            let hover_fg = if pressed { p.accent } else { p.foreground };
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(36.))
                .rounded(px(RADIUS_LG))
                .border_1()
                .border_color(if pressed {
                    p.border
                } else {
                    transparent_black()
                })
                .bg(bg)
                .text_color(fg)
                .child(icon(icon_name).size(px(16.)))
                .when(unavailable, |this| this.opacity(0.4))
                .when(!unavailable, |this| {
                    this.cursor_pointer()
                        .hover(move |style| style.bg(hover_bg).text_color(hover_fg))
                        .on_click(cx.listener(move |this, _, _, cx| action(this, cx)))
                })
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
                })
        };
        let zoom = self.zoom;
        let (width, height) = self.dimensions(edit.rotation);
        let output = (
            ((width * edit.crop.width).round() as u32).max(1),
            ((height * edit.crop.height).round() as u32).max(1),
        );
        let aspect = self.history.present.aspect;
        let entity = cx.entity().downgrade();
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_x_4()
            .gap_y_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(tool(
                        "screenshot-crop",
                        t("Crop"),
                        "crop",
                        self.cropping,
                        |this, cx| {
                            this.cropping = !this.cropping;
                            cx.notify();
                        },
                        cx,
                    ))
                    .child(tool(
                        "screenshot-rotate-left",
                        t("Rotate left"),
                        "rotate-ccw",
                        false,
                        |this, cx| this.rotate(-90, cx),
                        cx,
                    ))
                    .child(tool(
                        "screenshot-rotate-right",
                        t("Rotate right"),
                        "rotate-cw",
                        false,
                        |this, cx| this.rotate(90, cx),
                        cx,
                    ))
                    .child(tool(
                        "screenshot-flip-x",
                        t("Flip horizontal"),
                        "triangles-centerline-dashed-horizontal",
                        edit.flip_x,
                        |this, cx| this.transform(|edit| edit.flip_x = !edit.flip_x, false, cx),
                        cx,
                    ))
                    .child(tool(
                        "screenshot-flip-y",
                        t("Flip vertical"),
                        "triangles-centerline-dashed-vertical",
                        edit.flip_y,
                        |this, cx| this.transform(|edit| edit.flip_y = !edit.flip_y, false, cx),
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .w(px(176.))
                    .items_center()
                    .gap_3()
                    .child(
                        div().flex_1().child(
                            Slider::new("screenshot-rotation", edit.rotation as f32)
                                .range(-180., 180.)
                                .step(1.)
                                .touch()
                                .disabled(unavailable)
                                .on_change({
                                    let entity = entity.clone();
                                    move |value, _, cx| {
                                        entity
                                            .update(cx, |this, cx| {
                                                this.transform(
                                                    |edit| edit.rotation = value.round() as i32,
                                                    true,
                                                    cx,
                                                )
                                            })
                                            .ok();
                                    }
                                })
                                .on_commit({
                                    let entity = entity.clone();
                                    move |_, _, cx| {
                                        entity.update(cx, |this, cx| this.commit(cx)).ok();
                                    }
                                }),
                        ),
                    )
                    .child(
                        div()
                            .w(px(48.))
                            .flex_none()
                            .text_right()
                            .mono()
                            .fs_xs()
                            .text_color(p.foreground_muted)
                            .child(format!("{}°", edit.rotation)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("screenshot-zoom-out")
                            .ghost()
                            .size(ButtonSize::IconSm)
                            .icon("minus")
                            .tooltip(t("Zoom out"))
                            .disabled(unavailable || zoom <= ZOOM_MIN)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.set_zoom(zoom - 0.25, cx)),
                            ),
                    )
                    .child(
                        div().w(px(96.)).child(
                            Slider::new("screenshot-zoom", zoom)
                                .range(ZOOM_MIN, ZOOM_MAX)
                                .step(0.05)
                                .touch()
                                .disabled(unavailable)
                                .on_change({
                                    let entity = entity.clone();
                                    move |value, _, cx| {
                                        entity.update(cx, |this, cx| this.set_zoom(value, cx)).ok();
                                    }
                                }),
                        ),
                    )
                    .child(
                        Button::new("screenshot-zoom-in")
                            .ghost()
                            .size(ButtonSize::IconSm)
                            .icon("plus")
                            .tooltip(t("Zoom in"))
                            .disabled(unavailable || zoom >= ZOOM_MAX)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.set_zoom(zoom + 0.25, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .id("screenshot-fit")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(56.))
                    .h(px(28.))
                    .rounded(px(RADIUS_LG))
                    .mono()
                    .fs_xs()
                    .text_color(p.foreground_muted)
                    .child(format!("{}%", (zoom * 100.).round()))
                    .when(unavailable, |this| this.opacity(0.4))
                    .when(!unavailable, |this| {
                        let hover_bg = p.surface_raised;
                        let hover_fg = p.foreground;
                        this.cursor_pointer()
                            .hover(move |style| style.bg(hover_bg).text_color(hover_fg))
                            .on_click(cx.listener(|this, _, _, cx| this.set_zoom(1., cx)))
                    })
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(t("Fit image")).build(window, cx)
                    }),
            )
            .child(
                div()
                    .ml_auto()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(self.ratio_picker(aspect, unavailable, cx))
                    // Sized to the uncropped readout, the widest the crop can
                    // produce, so a narrower one never rewraps the row
                    // mid-drag.
                    .child(
                        div()
                            .relative()
                            .mono()
                            .fs_xs()
                            .text_color(p.foreground_faint)
                            .child(
                                div()
                                    .invisible()
                                    .child(format!("{} × {}", width as u32, height as u32)),
                            )
                            .child(div().absolute().inset_0().text_right().child(
                                if self.image_size().is_some() {
                                    format!("{} × {}", output.0, output.1)
                                } else {
                                    "—".to_owned()
                                },
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("screenshot-undo")
                                    .ghost()
                                    .size(ButtonSize::Icon)
                                    .icon("undo-2")
                                    .icon_size(16.)
                                    .tooltip(t("Undo (Ctrl+Z)"))
                                    .disabled(unavailable || !self.history.can_undo())
                                    .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
                            )
                            .child(
                                Button::new("screenshot-redo")
                                    .ghost()
                                    .size(ButtonSize::Icon)
                                    .icon("redo-2")
                                    .icon_size(16.)
                                    .tooltip(t("Redo (Ctrl+Shift+Z)"))
                                    .disabled(unavailable || !self.history.can_redo())
                                    .on_click(cx.listener(|this, _, _, cx| this.redo(cx))),
                            ),
                    ),
            )
    }

    /// The aspect ratio picker: a borderless small select whose menu aligns
    /// to its end.
    fn ratio_picker(&self, aspect: AspectRatio, unavailable: bool, cx: &mut Context<Self>) -> Div {
        let p = cx.palette().clone();
        let open = self.ratio_menu.is_open();
        let dismiss = cx.entity().downgrade();
        let pick = cx.entity().downgrade();
        div()
            .relative()
            .child(
                div()
                    .id("screenshot-ratio")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(28.))
                    .pl_3()
                    .pr(px(10.))
                    .rounded(px(RADIUS_LG))
                    .fs_sm()
                    .text_color(p.foreground)
                    .child(aspect.label())
                    .child(
                        icon("chevron-down")
                            .size(px(16.))
                            .text_color(p.foreground_dim),
                    )
                    .when(unavailable, |this| this.opacity(0.5))
                    .when(!unavailable, |this| {
                        this.cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.ratio_menu.toggle();
                                cx.notify();
                            }))
                    }),
            )
            .when(open, |this| {
                this.child(
                    Menu::new("screenshot-ratio-menu", move |_, cx| {
                        dismiss
                            .update(cx, |this, cx| {
                                this.ratio_menu.dismiss();
                                cx.notify();
                            })
                            .ok();
                    })
                    .blur()
                    .min_width(144.)
                    .entries(ASPECT_RATIOS.iter().enumerate().map(|(index, option)| {
                        let option = *option;
                        let pick = pick.clone();
                        MenuEntry::item(
                            SharedString::from(format!("screenshot-ratio-{index}")),
                            option.label(),
                            move |_, cx| {
                                pick.update(cx, |this, cx| this.set_aspect(option, cx)).ok();
                            },
                        )
                        .checked(option == aspect)
                    })),
                )
            })
    }

    fn crop_overlay(&self, bounds: Bounds<Pixels>) -> Div {
        let edit = self.edit();
        let crop = edit.crop;
        let (width, height) = self.dimensions(edit.rotation);
        let has_crop = !crop.is_full();
        let shade = black().opacity(0.667);
        let at = |value: f64| relative(value as f32);
        let line = white().opacity(0.2);
        let corner = |top: bool, left: bool| {
            div()
                .absolute()
                .size(px(CORNER_GRIP))
                .border_color(white())
                .map(|this| {
                    if top {
                        this.top_0().border_t_2()
                    } else {
                        this.bottom_0().border_b_2()
                    }
                })
                .map(|this| {
                    if left {
                        this.left_0().border_l_2()
                    } else {
                        this.right_0().border_r_2()
                    }
                })
        };
        div()
            .absolute()
            .left_0()
            .top_0()
            .w(bounds.size.width)
            .h(bounds.size.height)
            // The shade outside the crop.
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top_0()
                    .h(at(crop.y))
                    .bg(shade),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(at(1. - crop.y - crop.height))
                    .bg(shade),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(at(crop.y))
                    .h(at(crop.height))
                    .w(at(crop.x))
                    .bg(shade),
            )
            .child(
                div()
                    .absolute()
                    .right_0()
                    .top(at(crop.y))
                    .h(at(crop.height))
                    .w(at(1. - crop.x - crop.width))
                    .bg(shade),
            )
            .when(self.cropping, |this| {
                let output = (
                    ((width * crop.width).round() as u32).max(1),
                    ((height * crop.height).round() as u32).max(1),
                );
                this.child(
                    div()
                        .absolute()
                        .left(at(crop.x))
                        .top(at(crop.y))
                        .w(at(crop.width))
                        .h(at(crop.height))
                        .border_1()
                        .border_color(white().opacity(0.8))
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(relative(1. / 3.))
                                .h(relative(1. / 3.))
                                .border_t_1()
                                .border_b_1()
                                .border_color(line),
                        )
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(relative(1. / 3.))
                                .w(relative(1. / 3.))
                                .border_l_1()
                                .border_r_1()
                                .border_color(line),
                        )
                        .child(corner(true, true))
                        .child(corner(true, false))
                        .child(corner(false, true))
                        .child(corner(false, false))
                        .when(has_crop, |this| {
                            this.child(
                                div()
                                    .absolute()
                                    .bottom_2()
                                    .left_0()
                                    .right_0()
                                    .flex()
                                    .justify_center()
                                    .child(
                                        div()
                                            .px_2()
                                            .py_1()
                                            .rounded(px(RADIUS_SM))
                                            .border_1()
                                            .border_color(white().opacity(0.1))
                                            .bg(black().opacity(0.75))
                                            .mono()
                                            .text_size(px(10.))
                                            .line_height(px(10.))
                                            .text_color(white().opacity(0.9))
                                            .truncate()
                                            .child(format!("{} × {}", output.0, output.1)),
                                    ),
                            )
                        }),
                )
            })
    }

    /// The cursor the pointer shows over the image.
    fn cursor_at(&self, window: &Window) -> CursorStyle {
        if let Some(Drag::Pan { .. }) = self.drag {
            return CursorStyle::ClosedHand;
        }
        if !self.cropping {
            return if self.zoom > 1. {
                CursorStyle::OpenHand
            } else {
                CursorStyle::Arrow
            };
        }
        let position = window.mouse_position();
        match self.handle_at(position) {
            Some(CropHandle::N | CropHandle::S) => CursorStyle::ResizeUpDown,
            Some(CropHandle::E | CropHandle::W) => CursorStyle::ResizeLeftRight,
            Some(CropHandle::Nw | CropHandle::Se) => CursorStyle::ResizeUpLeftDownRight,
            Some(CropHandle::Ne | CropHandle::Sw) => CursorStyle::ResizeUpRightDownLeft,
            None => {
                let (x, y) = self.fraction(position);
                if self.edit().crop.can_move_at(x, y) {
                    CursorStyle::ClosedHand
                } else {
                    CursorStyle::Crosshair
                }
            }
        }
    }
}

impl Render for ScreenshotEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.stale.drain(..) {
            window.drop_image(image).ok();
        }
        let p = cx.palette().clone();
        let edit = self.edit();
        let content = self.content_bounds();
        let local = Bounds::new(content.origin - self.viewport.origin, content.size);
        let ready = self.image_size().is_some();
        let failed = matches!(self.source, Source::Failed);
        let show_overlay = ready && (self.cropping || !edit.is_default());
        let dragging = self.drag.is_some();
        let cursor = self.cursor_at(window);
        let measure = cx.entity().downgrade();
        let follow = cx.entity().downgrade();
        let tools = self.tools(cx);
        div()
            .id("screenshot-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event, _, cx| this.key_down(event, cx)))
            .on_key_up(cx.listener(|this, _, _, cx| {
                if this.drag.is_none() {
                    this.commit(cx);
                }
            }))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_3()
            .child(
                div()
                    .id("screenshot-viewport")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(px(RADIUS_MD))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event, window, cx| this.pointer_down(event, window, cx)),
                    )
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(|this, event, window, cx| this.pointer_down(event, window, cx)),
                    )
                    .on_scroll(cx.listener(|this, event, _, cx| this.wheel(event, cx)))
                    .child(
                        canvas(
                            move |bounds, _, cx| {
                                measure
                                    .update(cx, |this, cx| {
                                        if this.viewport != bounds {
                                            this.viewport = bounds;
                                            this.offset = this.clamp_offset(this.offset, this.zoom);
                                            cx.notify();
                                        }
                                    })
                                    .ok();
                            },
                            move |_, _, window, _| {
                                if !dragging {
                                    return;
                                }
                                // While dragging, follow the pointer anywhere
                                // in the window and finish on release.
                                let target = follow.clone();
                                window.on_mouse_event(
                                    move |event: &MouseMoveEvent, phase, _, cx| {
                                        if phase == DispatchPhase::Bubble {
                                            target
                                                .update(cx, |this, cx| {
                                                    this.pointer_move(event.position, cx)
                                                })
                                                .ok();
                                        }
                                    },
                                );
                                let target = follow.clone();
                                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                                    if phase == DispatchPhase::Bubble {
                                        target.update(cx, |this, cx| this.pointer_up(cx)).ok();
                                    }
                                });
                            },
                        )
                        .absolute()
                        .inset_0(),
                    )
                    .when(failed, |this| {
                        this.child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .px_4()
                                .fs_sm()
                                .text_color(p.danger)
                                .child(t("Couldn't open image")),
                        )
                    })
                    .when(self.viewport.size.width > px(0.), |this| {
                        this.child(
                            div()
                                .absolute()
                                .left(local.origin.x)
                                .top(local.origin.y)
                                .w(local.size.width)
                                .h(local.size.height)
                                .overflow_hidden()
                                .bg(black())
                                .cursor(cursor)
                                .when_some(self.preview.as_ref(), |this, (_, image)| {
                                    this.child(
                                        img(image.clone()).size_full().object_fit(ObjectFit::Fill),
                                    )
                                })
                                .when(show_overlay, |this| this.child(self.crop_overlay(local))),
                        )
                    }),
            )
            .child(tools)
    }
}

/// The server's upload limits (`ServerInfo.uploadLimits`), as it reported
/// them on connect.
pub fn upload_limits(cx: &App) -> Option<UploadLimits> {
    AppState::get(cx)
        .connection
        .as_ref()
        .and_then(|connection| connection.info.upload_limits.clone())
}

/// Decodes an image file into the full image and a preview-sized copy.
fn decode(bytes: &[u8]) -> Result<(RgbaImage, RgbaImage)> {
    let full = image::load_from_memory(bytes)?.to_rgba8();
    if full.width() == 0 || full.height() == 0 {
        bail!("the image is empty");
    }
    let longest = full.width().max(full.height());
    let small = if longest > PREVIEW_MAX {
        let scale = PREVIEW_MAX as f64 / longest as f64;
        image::imageops::resize(
            &full,
            ((full.width() as f64 * scale).round() as u32).max(1),
            ((full.height() as f64 * scale).round() as u32).max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        full.clone()
    };
    Ok((full, small))
}

/// `drawScreenshot`: the image flipped, then rotated about its center, on a
/// canvas sized to hold it. Pixels outside the image stay transparent.
fn transform(source: &RgbaImage, rotation: i32, flip_x: bool, flip_y: bool) -> RgbaImage {
    if rotation == 0 && !flip_x && !flip_y {
        return source.clone();
    }
    let (src_width, src_height) = (source.width(), source.height());
    let (width, height) = rotated_dimensions(src_width, src_height, rotation);
    let angle = (rotation as f64).to_radians();
    let (sin, cos) = angle.sin_cos();
    let (fx, fy) = (if flip_x { -1. } else { 1. }, if flip_y { -1. } else { 1. });
    let mut output = RgbaImage::new(width, height);
    let pixels = source.as_raw();
    let stride = src_width as usize * 4;
    let texel = |x: i64, y: i64| -> Option<&[u8]> {
        if x < 0 || y < 0 || x >= src_width as i64 || y >= src_height as i64 {
            return None;
        }
        let at = y as usize * stride + x as usize * 4;
        Some(&pixels[at..at + 4])
    };
    for (out_x, out_y, pixel) in output.enumerate_pixels_mut() {
        // Undo the canvas transform: flip, then rotate back.
        let rx = (out_x as f64 + 0.5 - width as f64 / 2.) * fx;
        let ry = (out_y as f64 + 0.5 - height as f64 / 2.) * fy;
        let sx = rx * cos + ry * sin + src_width as f64 / 2. - 0.5;
        let sy = -rx * sin + ry * cos + src_height as f64 / 2. - 0.5;
        let (x0, y0) = (sx.floor(), sy.floor());
        let (tx, ty) = (sx - x0, sy - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let mut color = [0f64; 3];
        let mut alpha = 0f64;
        let mut covered = 0f64;
        for (dx, dy, weight) in [
            (0, 0, (1. - tx) * (1. - ty)),
            (1, 0, tx * (1. - ty)),
            (0, 1, (1. - tx) * ty),
            (1, 1, tx * ty),
        ] {
            if weight <= 0. {
                continue;
            }
            if let Some(texel) = texel(x0 + dx, y0 + dy) {
                let a = texel[3] as f64 * weight;
                for (channel, value) in color.iter_mut().zip(texel) {
                    *channel += *value as f64 * a;
                }
                alpha += a;
                covered += weight;
            }
        }
        if covered > 0. && alpha > 0. {
            *pixel = image::Rgba([
                (color[0] / alpha).round() as u8,
                (color[1] / alpha).round() as u8,
                (color[2] / alpha).round() as u8,
                alpha.round().min(255.) as u8,
            ]);
        }
    }
    output
}

/// The transformed image cut to the crop, encoded as PNG.
fn export_png(source: &RgbaImage, edit: ScreenshotEdit) -> Result<Vec<u8>> {
    let canvas = transform(source, edit.rotation, edit.flip_x, edit.flip_y);
    let (width, height) = (canvas.width() as f64, canvas.height() as f64);
    let x = (edit.crop.x * width).round().max(0.) as u32;
    let y = (edit.crop.y * height).round().max(0.) as u32;
    let crop_width = ((edit.crop.width * width).round() as u32)
        .min(canvas.width().saturating_sub(x))
        .max(1);
    let crop_height = ((edit.crop.height * height).round() as u32)
        .min(canvas.height().saturating_sub(y))
        .max(1);
    let cropped = image::imageops::crop_imm(&canvas, x, y, crop_width, crop_height).to_image();
    let mut png = Vec::new();
    cropped
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|_| anyhow!(t("Could not export screenshot")))?;
    Ok(png)
}
