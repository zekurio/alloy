//! Eased wheel scrolling, as Chromium gives the web app.
//!
//! GPUI adds a wheel notch to a region's scroll offset in one step, so the
//! region jumps three lines in a single frame however fast the display is.
//! [`SmoothScrollExt::smooth_scroll`] spreads the notch over the following
//! frames instead.
//!
//! The region still handles the wheel itself. The wrapper notes the offset
//! before the event, and once the region has applied the notch it puts the
//! offset back and eases toward where the notch landed. Everything inside the
//! region therefore sees the wheel first, and a region that cannot move any
//! further passes the wheel on to the one around it.
//!
//! Only a wheel is eased. A touchpad reports the finger's own travel, a
//! programmatic `set_offset` is deliberate, and either one ends a motion
//! under way.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::*;

/// How fast the offset closes on its target: the angular frequency, per
/// second, of a critically damped spring. A notch is within 5% of its target
/// after about 130 ms and at rest after about 200 ms.
const STIFFNESS: f32 = 36.;
/// A motion ends within this many pixels of its target, once it is slower
/// than [`REST_SPEED`] pixels per second.
const REST_DISTANCE: f32 = 0.5;
const REST_SPEED: f32 = 30.;

pub trait SmoothScrollExt {
    /// Eases this region's wheel scrolling. Pass the handle the view keeps
    /// for the region, in place of `track_scroll`, or `None` when it keeps
    /// none.
    fn smooth_scroll<'a>(self, handle: impl Into<Option<&'a ScrollHandle>>) -> SmoothScroll;
}

impl SmoothScrollExt for Stateful<Div> {
    fn smooth_scroll<'a>(mut self, handle: impl Into<Option<&'a ScrollHandle>>) -> SmoothScroll {
        let id = self
            .interactivity()
            .element_id
            .clone()
            .expect("a stateful div has an id");
        SmoothScroll {
            id,
            region: Some(self),
            handle: handle.into().cloned(),
        }
    }
}

/// A scroll region with eased wheel scrolling. Styles, listeners, and
/// children added to it go to the region.
pub struct SmoothScroll {
    id: ElementId,
    region: Option<Stateful<Div>>,
    handle: Option<ScrollHandle>,
}

impl SmoothScroll {
    fn region(&mut self) -> &mut Stateful<Div> {
        self.region
            .as_mut()
            .expect("the region is only taken for layout")
    }
}

impl Styled for SmoothScroll {
    fn style(&mut self) -> &mut StyleRefinement {
        self.region().style()
    }
}

impl ParentElement for SmoothScroll {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.region().extend(elements);
    }
}

impl InteractiveElement for SmoothScroll {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.region().interactivity()
    }
}

/// The eased offset of one region.
#[derive(Default)]
struct Motion {
    /// Where the wheel has asked the region to rest; `None` at rest.
    target: Option<f32>,
    position: f32,
    velocity: f32,
    /// The offset written by the last step. Any other offset on the handle
    /// means something else moved the region.
    applied: Pixels,
    stepped_at: Option<Instant>,
}

impl Motion {
    /// Takes a wheel `delta` the region applied on top of `from`, and returns
    /// whether the region has anywhere to go.
    fn push(&mut self, from: Pixels, delta: f32, max: Pixels, now: Instant) -> bool {
        if self.applied != from {
            self.target = None;
        }
        let base = self.target.unwrap_or(from.as_f32());
        let target = (base + delta).clamp(-max.as_f32(), 0.);
        if self.target.is_none() {
            if target == base {
                return false;
            }
            self.position = base;
            self.velocity = 0.;
            self.applied = from;
            self.stepped_at = Some(now);
        }
        self.target = Some(target);
        true
    }

    /// Advances to `now` and returns the offset to draw, or `None` at rest
    /// and when `current` shows that something else moved the region.
    fn step(&mut self, current: Pixels, now: Instant) -> Option<f32> {
        let target = self.target?;
        if current != self.applied {
            self.target = None;
            return None;
        }
        let elapsed = self
            .stepped_at
            .replace(now)
            .map_or(0., |at| now.saturating_duration_since(at).as_secs_f32());
        // The closed form of the spring, exact for any frame time.
        let distance = self.position - target;
        let decay = (-STIFFNESS * elapsed).exp();
        let drift = self.velocity + STIFFNESS * distance;
        self.position = target + (distance + drift * elapsed) * decay;
        self.velocity = (self.velocity - drift * STIFFNESS * elapsed) * decay;
        if (self.position - target).abs() < REST_DISTANCE && self.velocity.abs() < REST_SPEED {
            self.position = target;
            self.target = None;
        }
        Some(self.position)
    }
}

/// The handle a region without one of its own scrolls with, and its motion.
type Saved = (ScrollHandle, Rc<RefCell<Motion>>);

#[doc(hidden)]
pub struct SmoothScrollLayout {
    region: AnyElement,
    handle: ScrollHandle,
    motion: Rc<RefCell<Motion>>,
}

impl Element for SmoothScroll {
    type RequestLayoutState = SmoothScrollLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, SmoothScrollLayout) {
        let (own_handle, motion) = window.with_element_state(
            id.expect("SmoothScroll has an id"),
            |saved: Option<Saved>, _| {
                let saved = saved.unwrap_or_else(|| (ScrollHandle::new(), Rc::default()));
                (saved.clone(), saved)
            },
        );
        let handle = self.handle.take().unwrap_or(own_handle);
        let mut region = self
            .region
            .take()
            .expect("the region is laid out once")
            .track_scroll(&handle)
            .into_any_element();
        let layout = region.request_layout(window, cx);
        (
            layout,
            SmoothScrollLayout {
                region,
                handle,
                motion,
            },
        )
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        layout: &mut SmoothScrollLayout,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Before the region reads the offset for this frame.
        let offset = layout.handle.offset();
        let mut motion = layout.motion.borrow_mut();
        if let Some(position) = motion.step(offset.y, Instant::now()) {
            // Whole device pixels, so text and edges stay sharp in motion.
            let y = window.pixel_snap(px(position));
            motion.applied = y;
            layout.handle.set_offset(point(offset.x, y));
            if motion.target.is_some() {
                window.request_animation_frame();
            }
        }
        drop(motion);
        layout.region.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        layout: &mut SmoothScrollLayout,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // Registered before the region paints, so it runs first in the
        // capture phase and, in the bubble phase, right after the region's
        // own scroll listener.
        let handle = layout.handle.clone();
        let motion = layout.motion.clone();
        let view = window.current_view();
        let mut before = None;
        window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                before = Some(handle.offset());
                return;
            }
            let Some(before) = before.take() else {
                return;
            };
            let after = handle.offset();
            if after.y == before.y
                || !matches!(event.delta, ScrollDelta::Lines(_))
                || cx.reduce_motion()
            {
                return;
            }
            handle.set_offset(point(after.x, before.y));
            let moving = motion.borrow_mut().push(
                before.y,
                (after.y - before.y).as_f32(),
                handle.max_offset().y,
                Instant::now(),
            );
            if moving {
                cx.stop_propagation();
                cx.notify(view);
            }
        });
        layout.region.paint(window, cx);
    }
}
