//! The libmpv side of the player.
//!
//! Threads and callbacks: mpv decodes and plays on its own threads. Its
//! wakeup callback pings a channel that a GPUI task drains with
//! `mpv_wait_event(0)` on the main thread. Video goes through mpv's software
//! render API on one render thread per player: mpv's update callback wakes
//! it, it renders the new frame at the size the view asked for into an
//! aligned buffer, copies it out as opaque BGRA, and pings a second channel;
//! a GPUI task wraps the frame in a `RenderImage` and repaints. Only the
//! newest frame is kept, so a slow UI drops frames instead of queueing them.
//!
//! Every request from the main thread is asynchronous, so a busy mpv core
//! never stalls the UI. Dropping an [`Engine`] stops the callbacks, then a
//! short-lived thread joins the render thread (which frees the render
//! context) and destroys the core, in that order, as libmpv requires.

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

use anyhow::{Result, anyhow};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use libmpv2::{Format, Mpv};
use libmpv2_sys as sys;

/// One rendered video frame: tightly packed, opaque BGRA.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The properties the player observes, by `reply_userdata`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum Prop {
    TimePos = 1,
    Duration,
    Pause,
    EofReached,
    Volume,
    Mute,
    Width,
    Height,
    CacheTime,
    PausedForCache,
}

const OBSERVED: [(Prop, &str, Format); 10] = [
    (Prop::TimePos, "time-pos", Format::Double),
    (Prop::Duration, "duration", Format::Double),
    (Prop::Pause, "pause", Format::Flag),
    (Prop::EofReached, "eof-reached", Format::Flag),
    (Prop::Volume, "volume", Format::Double),
    (Prop::Mute, "mute", Format::Flag),
    (Prop::Width, "dwidth", Format::Int64),
    (Prop::Height, "dheight", Format::Int64),
    (Prop::CacheTime, "demuxer-cache-time", Format::Double),
    (Prop::PausedForCache, "paused-for-cache", Format::Flag),
];

/// A property value; `None` while mpv has none (no file, no video).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    None,
    Number(f64),
    Flag(bool),
}

impl Value {
    pub fn number(self) -> Option<f64> {
        match self {
            Value::Number(value) if value.is_finite() => Some(value),
            _ => None,
        }
    }

    pub fn flag(self) -> bool {
        matches!(self, Value::Flag(true))
    }
}

#[derive(Debug)]
pub enum Event {
    Property(Prop, Value),
    FileLoaded,
    /// The file stopped; `error` when it failed to load or play.
    EndFile {
        error: bool,
    },
}

/// The view's side of the render thread.
struct RenderShared {
    state: Mutex<RenderState>,
    wake: Condvar,
    frame: Mutex<Option<Frame>>,
    frames: UnboundedSender<()>,
}

#[derive(Default)]
struct RenderState {
    /// mpv's update callback fired.
    update: bool,
    /// The target size changed: draw the current frame again.
    redraw: bool,
    quit: bool,
    target: Option<(u32, u32)>,
}

/// The wakeup callback's context: pings the event channel once per batch.
struct Wakeup {
    pending: AtomicBool,
    events: UnboundedSender<()>,
}

struct RenderContext(*mut sys::mpv_render_context);

// SAFETY: the render context is used by one thread at a time: created on the
// main thread, then owned by the render thread until it frees it.
unsafe impl Send for RenderContext {}

impl Drop for RenderContext {
    fn drop(&mut self) {
        // SAFETY: the only owner frees it, once; this also drops the update
        // callback.
        unsafe { sys::mpv_render_context_free(self.0) };
    }
}

/// What the render thread owns. Fields drop in order, so the context (and
/// its update callback) goes before the state that callback points at, on
/// every way out: the loop ending, a panic, or the thread never starting.
struct Renderer {
    context: RenderContext,
    shared: Arc<RenderShared>,
}

pub struct Engine {
    mpv: Option<Mpv>,
    wakeup: *const Wakeup,
    render: Arc<RenderShared>,
    render_thread: Option<JoinHandle<()>>,
}

/// The receivers of an [`Engine`]'s pings: events to drain, frames to take.
pub struct Signals {
    pub events: UnboundedReceiver<()>,
    pub frames: UnboundedReceiver<()>,
}

impl Engine {
    pub fn new() -> Result<(Self, Signals)> {
        let mpv = Mpv::with_initializer(|init| {
            init.set_option("vo", "libmpv".to_owned())?;
            init.set_option("keep-open", "yes".to_owned())?;
            // Decoded frames are read back for the software renderer.
            init.set_option("hwdec", "auto-copy-safe".to_owned())?;
            for (name, value) in [
                ("load-scripts", "no"),
                ("ytdl", "no"),
                ("osd-level", "0"),
                ("input-default-bindings", "no"),
                ("input-vo-keyboard", "no"),
                ("sub-auto", "no"),
                ("audio-display", "no"),
                ("audio-client-name", "Alloy"),
            ] {
                if init.set_option(name, value.to_owned()).is_err() {
                    log::debug!("mpv rejected option {name}");
                }
            }
            Ok(())
        })
        .map_err(|error| anyhow!("Could not start mpv: {error}"))?;
        for (prop, name, format) in OBSERVED {
            mpv.observe_property(name, format, prop as u64)
                .map_err(|error| anyhow!("Could not observe {name}: {error}"))?;
        }

        let (event_sender, events) = unbounded();
        let (frame_sender, frames) = unbounded();
        let render = Arc::new(RenderShared {
            state: Mutex::new(RenderState::default()),
            wake: Condvar::new(),
            frame: Mutex::new(None),
            frames: frame_sender,
        });

        let mut context = ptr::null_mut();
        let mut params = [
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                data: sys::MPV_RENDER_API_TYPE_SW.as_ptr() as *mut c_void,
            },
            END_PARAM,
        ];
        // SAFETY: `params` is terminated and outlives the call.
        let status = unsafe {
            sys::mpv_render_context_create(&mut context, mpv.ctx.as_ptr(), params.as_mut_ptr())
        };
        if status < 0 {
            return Err(anyhow!(
                "Could not create the mpv renderer: {}",
                sys::mpv_error_str(status)
            ));
        }
        let renderer = Renderer {
            context: RenderContext(context),
            shared: render.clone(),
        };
        // SAFETY: the renderer holds a clone of `render` until after it frees
        // the context, which also unregisters this callback.
        unsafe {
            sys::mpv_render_context_set_update_callback(
                context,
                Some(on_render_update),
                Arc::as_ptr(&render) as *mut c_void,
            );
        }
        let render_thread = std::thread::Builder::new()
            .name("mpv-render".into())
            .spawn(move || render_loop(renderer))?;

        let wakeup = Arc::into_raw(Arc::new(Wakeup {
            pending: AtomicBool::new(false),
            events: event_sender,
        }));
        // SAFETY: `wakeup` stays alive until `Drop` unregisters the callback.
        unsafe {
            sys::mpv_set_wakeup_callback(mpv.ctx.as_ptr(), Some(on_wakeup), wakeup as *mut c_void);
        }
        Ok((
            Self {
                mpv: Some(mpv),
                wakeup,
                render,
                render_thread: Some(render_thread),
            },
            Signals { events, frames },
        ))
    }

    fn handle(&self) -> *mut sys::mpv_handle {
        self.mpv
            .as_ref()
            .map_or(ptr::null_mut(), |mpv| mpv.ctx.as_ptr())
    }

    /// Queues a command. The arguments may hold secrets (headers), so only
    /// the command name is ever logged.
    pub fn command(&self, args: &[&str]) {
        let Ok(owned) = args
            .iter()
            .map(|arg| CString::new(*arg))
            .collect::<Result<Vec<_>, _>>()
        else {
            log::warn!("mpv command {} has a NUL byte", args[0]);
            return;
        };
        let mut pointers: Vec<*const c_char> = owned.iter().map(|arg| arg.as_ptr()).collect();
        pointers.push(ptr::null());
        // SAFETY: the argument array is NUL-terminated; mpv copies it.
        let status = unsafe { sys::mpv_command_async(self.handle(), 0, pointers.as_mut_ptr()) };
        if status < 0 {
            log::warn!(
                "mpv command {} failed: {}",
                args[0],
                sys::mpv_error_str(status)
            );
        }
    }

    pub fn set(&self, name: &str, value: &str) {
        self.command(&["set", name, value]);
    }

    /// The next queued event, without waiting.
    pub fn next_event(&self) -> Option<Event> {
        let wakeup = self.wakeup;
        // SAFETY: the handle is alive, and only the main thread waits on it.
        // The callback context outlives the handle's callbacks.
        unsafe {
            (*wakeup).pending.store(false, Ordering::Release);
            loop {
                let event = &*sys::mpv_wait_event(self.handle(), 0.);
                match event.event_id {
                    sys::mpv_event_id_MPV_EVENT_NONE => return None,
                    sys::mpv_event_id_MPV_EVENT_FILE_LOADED => return Some(Event::FileLoaded),
                    sys::mpv_event_id_MPV_EVENT_END_FILE => {
                        let end = &*(event.data as *const sys::mpv_event_end_file);
                        if end.reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_ERROR {
                            let reason = CStr::from_ptr(sys::mpv_error_string(end.error));
                            log::warn!("mpv could not play the media: {reason:?}");
                        }
                        return Some(Event::EndFile {
                            error: end.reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_ERROR,
                        });
                    }
                    sys::mpv_event_id_MPV_EVENT_PROPERTY_CHANGE => {
                        let Some(prop) = OBSERVED
                            .iter()
                            .find(|(prop, ..)| *prop as u64 == event.reply_userdata)
                            .map(|(prop, ..)| *prop)
                        else {
                            continue;
                        };
                        let property = &*(event.data as *const sys::mpv_event_property);
                        let value = match property.format {
                            sys::mpv_format_MPV_FORMAT_DOUBLE => {
                                Value::Number(*(property.data as *const f64))
                            }
                            sys::mpv_format_MPV_FORMAT_INT64 => {
                                Value::Number(*(property.data as *const i64) as f64)
                            }
                            sys::mpv_format_MPV_FORMAT_FLAG => {
                                Value::Flag(*(property.data as *const i32) != 0)
                            }
                            _ => Value::None,
                        };
                        return Some(Event::Property(prop, value));
                    }
                    _ => continue,
                }
            }
        }
    }

    pub fn take_frame(&self) -> Option<Frame> {
        self.render.frame.lock().ok()?.take()
    }

    pub fn target(&self) -> Target {
        Target(self.render.clone())
    }
}

/// Sets the size frames render at, from the view's prepaint.
pub struct Target(Arc<RenderShared>);

impl Target {
    /// In device pixels; `None` until the view knows its bounds and the
    /// video's size. A change redraws the current frame.
    pub fn set(&self, target: Option<(u32, u32)>) {
        let Ok(mut state) = self.0.state.lock() else {
            return;
        };
        if state.target != target {
            state.target = target;
            state.redraw = true;
            self.0.wake.notify_one();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: after this returns mpv no longer calls the wakeup callback,
        // so its context can go.
        unsafe {
            sys::mpv_set_wakeup_callback(self.handle(), None, ptr::null_mut());
            drop(Arc::from_raw(self.wakeup));
        }
        if let Ok(mut state) = self.render.state.lock() {
            state.quit = true;
            self.render.wake.notify_one();
        }
        // Freeing the render context waits for mpv to stop the video
        // output, and destroying the core waits for it to shut down: off the
        // main thread, and in that order.
        let parts = Arc::new(Mutex::new(Some((
            self.render_thread.take(),
            self.mpv.take(),
        ))));
        let teardown = std::thread::Builder::new()
            .name("mpv-teardown".into())
            .spawn({
                let parts = parts.clone();
                move || shut_down(&parts)
            });
        if let Err(error) = teardown {
            // Never drop the core while the render thread may still use it.
            log::warn!("Could not stop mpv in the background: {error}");
            shut_down(&parts);
        }
    }
}

type Parts = Mutex<Option<(Option<JoinHandle<()>>, Option<Mpv>)>>;

/// Joins the render thread, then destroys the core.
fn shut_down(parts: &Parts) {
    let parts = parts.lock().ok().and_then(|mut parts| parts.take());
    if let Some((render_thread, mpv)) = parts {
        if let Some(thread) = render_thread {
            let _ = thread.join();
        }
        drop(mpv);
    }
}

const END_PARAM: sys::mpv_render_param = sys::mpv_render_param {
    type_: 0,
    data: ptr::null_mut(),
};

unsafe extern "C" fn on_wakeup(context: *mut c_void) {
    // SAFETY: `context` is the `Wakeup` registered in `Engine::new`.
    let wakeup = unsafe { &*(context as *const Wakeup) };
    if !wakeup.pending.swap(true, Ordering::AcqRel) {
        let _ = wakeup.events.unbounded_send(());
    }
}

unsafe extern "C" fn on_render_update(context: *mut c_void) {
    // SAFETY: `context` is the `RenderShared` the render thread keeps alive.
    let shared = unsafe { &*(context as *const RenderShared) };
    if let Ok(mut state) = shared.state.lock() {
        state.update = true;
        shared.wake.notify_one();
    }
}

/// A 64-byte aligned block, so the render target meets mpv's SIMD alignment.
#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Block([u8; 64]);

fn render_loop(renderer: Renderer) {
    let (context, shared) = (&renderer.context, &renderer.shared);
    let mut scratch: Vec<Block> = Vec::new();
    // mpv's "bgra" comes out opaque for video, so GPUI takes it as is. It is
    // an internal format name, though: should mpv refuse it, fall back to the
    // documented "bgr0" and make its garbage padding byte opaque.
    let mut format = c"bgra";
    loop {
        let (update, redraw, target) = {
            let Ok(mut state) = shared.state.lock() else {
                break;
            };
            while !state.update && !state.redraw && !state.quit {
                state = match shared.wake.wait(state) {
                    Ok(state) => state,
                    Err(_) => return,
                };
            }
            if state.quit {
                break;
            }
            let wake = (state.update, state.redraw, state.target);
            state.update = false;
            state.redraw = false;
            wake
        };
        // SAFETY: this thread owns the context.
        let new_frame = update
            && unsafe { sys::mpv_render_context_update(context.0) }
                & sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME as u64
                != 0;
        if !new_frame && !redraw {
            continue;
        }
        // mpv waits for every frame it queues to be rendered, so a frame
        // that arrives before the view has a size still renders, unseen.
        let (width, height) = target.unwrap_or((64, 36));
        let stride = (width as usize * 4).div_ceil(64) * 64;
        let blocks = stride * height as usize / 64;
        if scratch.len() < blocks {
            scratch.resize(blocks, Block([0; 64]));
        }
        let mut size = [width as i32, height as i32];
        let mut stride_param = stride;
        let mut params = [
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
                data: size.as_mut_ptr() as *mut c_void,
            },
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
                data: format.as_ptr() as *mut c_void,
            },
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
                data: &mut stride_param as *mut usize as *mut c_void,
            },
            sys::mpv_render_param {
                type_: sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
                data: scratch.as_mut_ptr() as *mut c_void,
            },
            END_PARAM,
        ];
        // SAFETY: the buffer holds `stride * height` bytes; the parameters
        // outlive the call.
        let status = unsafe { sys::mpv_render_context_render(context.0, params.as_mut_ptr()) };
        if status < 0 {
            log::warn!("mpv could not render: {}", sys::mpv_error_str(status));
            if format == c"bgra" {
                format = c"bgr0";
                shared
                    .state
                    .lock()
                    .map(|mut state| state.redraw = true)
                    .ok();
            }
            continue;
        }
        if target.is_none() {
            continue;
        }
        // SAFETY: `scratch` is plain bytes, at least `stride * height` long.
        let bytes = unsafe {
            std::slice::from_raw_parts(scratch.as_ptr() as *const u8, stride * height as usize)
        };
        let row = width as usize * 4;
        let mut pixels = vec![0; row * height as usize];
        for (out, line) in pixels.chunks_exact_mut(row).zip(bytes.chunks_exact(stride)) {
            out.copy_from_slice(&line[..row]);
            if format == c"bgr0" {
                for pixel in out.as_chunks_mut::<4>().0 {
                    pixel[3] = 255;
                }
            }
        }
        let fresh = shared
            .frame
            .lock()
            .map(|mut slot| {
                slot.replace(Frame {
                    width,
                    height,
                    pixels,
                })
                .is_none()
            })
            .unwrap_or(false);
        if fresh {
            let _ = shared.frames.unbounded_send(());
        }
    }
    // Dropping `renderer` frees the context, then lets go of `shared`.
}
