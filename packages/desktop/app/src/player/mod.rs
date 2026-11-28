//! The video player (`VideoPlayer` / `PlayerCore` in the web app): libmpv
//! decodes and renders frames in software ([`engine`]), GPUI paints them, and
//! the web player's chrome ([`chrome`]) draws over them.

mod chrome;
mod engine;
mod keyboard;

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use smallvec::smallvec;

use crate::app::AppState;
use crate::i18n::t;
use crate::images;
use crate::theme::ActivePalette;
use crate::ui::{TextScale, spinner};

use keyboard::KeyCommand;

/// What to play: an http(s) URL (with headers, e.g. the session cookie for
/// same-server media) or a local file path.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerSource {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

impl PlayerSource {
    pub fn url(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            headers: Vec::new(),
        }
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct PlayerOptions {
    /// Draw the player chrome (play, scrubber, volume, settings, fullscreen).
    pub controls: bool,
    pub autoplay: bool,
    pub looped: bool,
    /// Where to start, in the player's timeline (seconds).
    pub initial_time: f64,
    /// The window of the source that maps to the player's zero-based
    /// timeline, in source seconds (`playbackRange`). Trims preview this way.
    pub range: Option<(f64, f64)>,
    /// Shown until the first frame.
    pub poster: Option<String>,
    pub poster_blurhash: Option<String>,
    /// A duration to show before the media reports its own.
    pub duration_hint: Option<f64>,
    /// The owner reports playback failures from [`PlayerEvent::Error`]
    /// (`onPlaybackError`), so the player goes idle instead of showing them.
    pub report_errors: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerEvent {
    /// Metadata arrived; `duration` is in the player's timeline.
    Loaded {
        duration: f64,
    },
    PlayingChanged(bool),
    /// The position moved (throttled), in the player's timeline.
    TimeUpdate(f64),
    /// The first frame is on screen.
    FrameReady,
    Ended,
    Error(String),
    /// A click on the video itself (`onVideoClick`), when the chrome is off.
    VideoClick,
}

/// Emitted once per media after a fifth of it has played, seeks and replays
/// not counted (`onPlayThreshold`): the clip viewer records a view on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayThresholdReached;

/// An entry of the quality menu (`QualityOption`) and the media it plays.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerQuality {
    pub id: String,
    pub label: SharedString,
    pub source: PlayerSource,
}

/// The playback speeds the settings menu offers (`PLAYBACK_RATES`).
const PLAYBACK_RATES: [f32; 8] = [0.25, 0.5, 0.75, 1., 1.25, 1.5, 1.75, 2.];
const TIME_UPDATE_INTERVAL: Duration = Duration::from_millis(250);
const PLAY_THRESHOLD: f64 = 0.2;

#[derive(Clone, Debug, PartialEq)]
enum Status {
    Loading,
    Ready,
    Error(SharedString),
    /// The load failed and the owner reported it: idle, and Play tries the
    /// source again.
    Failed,
}

/// The volume every player shares (`lib/player-volume.ts`), saved in the
/// preferences as `native.playerVolume`.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct PlayerVolume {
    volume: f32,
    muted: bool,
}

const VOLUME_KEY: &str = "playerVolume";
const VOLUME_PERSIST_DELAY: Duration = Duration::from_millis(200);

struct SharedVolume {
    current: PlayerVolume,
    persist: Option<Task<()>>,
}

impl Global for SharedVolume {}

impl PlayerVolume {
    fn get(cx: &mut App) -> Self {
        if let Some(shared) = cx.try_global::<SharedVolume>() {
            return shared.current;
        }
        let saved = AppState::get(cx)
            .preferences
            .value::<PlayerVolume>(VOLUME_KEY)
            .map(|saved| PlayerVolume {
                volume: saved.volume.clamp(0., 1.),
                muted: saved.muted,
            })
            .unwrap_or(PlayerVolume {
                volume: 1.,
                muted: false,
            });
        cx.set_global(SharedVolume {
            current: saved,
            persist: None,
        });
        saved
    }

    /// Updates every player at once and saves at most every 200 ms.
    fn set(next: PlayerVolume, cx: &mut App) {
        let next = PlayerVolume {
            volume: next.volume.clamp(0., 1.),
            muted: next.muted,
        };
        if PlayerVolume::get(cx) == next {
            return;
        }
        let shared = cx.global_mut::<SharedVolume>();
        shared.current = next;
        if shared.persist.is_none() {
            let task = cx.spawn(async move |cx| {
                cx.background_executor().timer(VOLUME_PERSIST_DELAY).await;
                cx.update(|cx| {
                    let shared = cx.global_mut::<SharedVolume>();
                    shared.persist = None;
                    let current = shared.current;
                    AppState::get(cx)
                        .preferences
                        .set_value(VOLUME_KEY, &current);
                });
            });
            cx.global_mut::<SharedVolume>().persist = Some(task);
        }
    }

    /// mpv's volume is cubic; the web's is linear amplitude.
    fn mpv_volume(self) -> String {
        format!("{:.2}", 100. * self.volume.cbrt())
    }
}

/// Which parts of the media have played, so a seek or replay never counts
/// twice toward the view threshold (`createPlayThresholdTracker`).
#[derive(Default)]
struct Watched {
    buckets: Vec<bool>,
    fired: bool,
}

impl Watched {
    const BUCKETS: usize = 200;

    /// Marks `from..to` played; true when the threshold is first crossed.
    fn record(&mut self, from: f64, to: f64, duration: f64) -> bool {
        if self.fired || duration <= 0. || to <= from || to - from > 1. {
            return false;
        }
        if self.buckets.is_empty() {
            self.buckets = vec![false; Self::BUCKETS];
        }
        let bucket = |time: f64| ((time / duration) * Self::BUCKETS as f64) as usize;
        let last = bucket(to).min(Self::BUCKETS - 1);
        for watched in &mut self.buckets[bucket(from).min(last)..=last] {
            *watched = true;
        }
        let played = self.buckets.iter().filter(|watched| **watched).count();
        self.fired = played as f64 >= Self::BUCKETS as f64 * PLAY_THRESHOLD;
        self.fired
    }
}

pub struct VideoPlayer {
    source: PlayerSource,
    options: PlayerOptions,
    engine: Option<engine::Engine>,
    focus: FocusHandle,
    status: Status,
    /// mpv's `pause` and `eof-reached`.
    paused: bool,
    at_eof: bool,
    playing: bool,
    /// `time-pos` and `duration`, in source seconds.
    media_time: f64,
    media_duration: f64,
    /// The end of the buffered media, in source seconds.
    cached_until: f64,
    buffering: bool,
    buffering_timer: Option<Task<()>>,
    video_size: Option<(f64, f64)>,
    speed: f32,
    has_frame: bool,
    /// The poster stays over new media until it plays or seeks.
    poster_held: bool,
    /// Playback reached the end of `range` (or the media).
    range_ended: bool,
    loaded_reported: bool,
    /// A quality switch is loading the new media.
    switching_quality: bool,
    qualities: Vec<PlayerQuality>,
    quality: Option<String>,
    horizontal_seek: bool,
    volume: PlayerVolume,
    frame: Option<Arc<RenderImage>>,
    /// The frame last handed to a paint, which then sits in the atlas.
    painted: Option<ImageId>,
    /// Frames that were painted and must leave the atlas.
    retired: Vec<Arc<RenderImage>>,
    last_time_update: Option<Instant>,
    watched: Watched,
    fullscreen: bool,
    /// Whether the window was fullscreen when its bounds last changed.
    window_fullscreen: bool,
    chrome: chrome::ChromeState,
    _tasks: Vec<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PlayerEvent> for VideoPlayer {}
impl EventEmitter<PlayThresholdReached> for VideoPlayer {}

impl VideoPlayer {
    pub fn new(
        source: PlayerSource,
        options: PlayerOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut tasks = Vec::new();
        let engine = match engine::Engine::new() {
            Ok((engine, signals)) => {
                tasks.push(cx.spawn(async move |this, cx| {
                    use futures::StreamExt as _;
                    let mut events = signals.events;
                    while events.next().await.is_some() {
                        if this.update(cx, |this, cx| this.drain_events(cx)).is_err() {
                            break;
                        }
                    }
                }));
                tasks.push(cx.spawn(async move |this, cx| {
                    use futures::StreamExt as _;
                    let mut frames = signals.frames;
                    while frames.next().await.is_some() {
                        if this.update(cx, |this, cx| this.take_frame(cx)).is_err() {
                            break;
                        }
                    }
                }));
                Some(engine)
            }
            Err(error) => {
                log::warn!("{error:#}");
                None
            }
        };
        let subscriptions = vec![
            cx.observe_global::<SharedVolume>(|this, cx| this.apply_volume(cx)),
            cx.observe_window_bounds(window, |this, window, cx| {
                // The window manager can leave fullscreen on its own; a
                // request still on its way doesn't count.
                let now = window.is_fullscreen();
                if this.fullscreen && this.window_fullscreen && !now {
                    this.fullscreen = false;
                    this.set_chrome_visible(true, cx);
                }
                this.window_fullscreen = now;
            }),
        ];
        cx.on_release_in(window, |this, window, cx| {
            if this.fullscreen && window.is_fullscreen() {
                window.toggle_fullscreen();
            }
            for image in this.frame.take().into_iter().chain(this.retired.drain(..)) {
                cx.drop_image(image, Some(window));
            }
        })
        .detach();
        let mut player = Self {
            source,
            options,
            engine,
            focus: cx.focus_handle(),
            status: Status::Loading,
            paused: true,
            at_eof: false,
            playing: false,
            media_time: 0.,
            media_duration: 0.,
            cached_until: 0.,
            buffering: false,
            buffering_timer: None,
            video_size: None,
            speed: 1.,
            has_frame: false,
            poster_held: true,
            range_ended: false,
            loaded_reported: false,
            switching_quality: false,
            qualities: Vec::new(),
            quality: None,
            horizontal_seek: true,
            volume: PlayerVolume::get(cx),
            frame: None,
            painted: None,
            retired: Vec::new(),
            last_time_update: None,
            watched: Watched::default(),
            fullscreen: false,
            window_fullscreen: window.is_fullscreen(),
            chrome: chrome::ChromeState::default(),
            _tasks: tasks,
            _subscriptions: subscriptions,
        };
        player.load(None, cx);
        player
    }

    /// Swaps the media, keeping volume.
    pub fn set_source(
        &mut self,
        source: PlayerSource,
        options: PlayerOptions,
        cx: &mut Context<Self>,
    ) {
        self.source = source;
        self.options = options;
        self.qualities.clear();
        self.quality = None;
        self.load(None, cx);
    }

    pub fn source(&self) -> &PlayerSource {
        &self.source
    }

    /// The quality menu's entries and the one playing; picking another
    /// switches media and resumes where playback was.
    pub fn set_qualities(
        &mut self,
        qualities: Vec<PlayerQuality>,
        selected: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.qualities = qualities;
        self.quality = selected;
        cx.notify();
    }

    /// Whether Left and Right seek (`enableHorizontalSeekShortcuts`); the
    /// clip viewer pages with them instead.
    pub fn set_horizontal_seek_shortcuts(&mut self, enabled: bool) {
        self.horizontal_seek = enabled;
    }

    pub fn play(&mut self, cx: &mut Context<Self>) {
        match self.status {
            Status::Error(_) => return,
            Status::Failed => {
                self.load(Some((self.position(), true)), cx);
                return;
            }
            Status::Loading | Status::Ready => {}
        }
        let duration = self.duration().unwrap_or(0.);
        if self.range_ended || self.at_eof || (duration > 0. && self.position() >= duration - 0.01)
        {
            self.seek_media(self.to_media(0.));
        }
        self.range_ended = false;
        self.at_eof = false;
        self.paused = false;
        if let Some(engine) = &self.engine {
            engine.set("pause", "no");
        }
        self.update_playing(cx);
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        self.paused = true;
        if let Some(engine) = &self.engine {
            engine.set("pause", "yes");
        }
        self.update_playing(cx);
    }

    pub fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        if self.playing {
            self.pause(cx)
        } else {
            self.play(cx)
        }
    }

    /// Seeks to `seconds` in the player's timeline.
    pub fn seek(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let duration = self.duration().unwrap_or(0.);
        let max = if duration > 0. { duration } else { seconds };
        let target = if seconds.is_finite() {
            seconds.clamp(0., max.max(0.))
        } else {
            0.
        };
        self.seek_media(self.to_media(target));
        self.range_ended = duration > 0. && target >= duration - 0.01;
        self.poster_held = false;
        self.last_time_update = Some(Instant::now());
        cx.emit(PlayerEvent::TimeUpdate(target));
        cx.notify();
    }

    pub fn position(&self) -> f64 {
        self.to_playback(self.media_time)
    }

    pub fn duration(&self) -> Option<f64> {
        let duration = self.playback_duration();
        (duration > 0.).then_some(duration)
    }

    pub fn volume(&self) -> f32 {
        self.volume.volume
    }

    /// Sets the volume every player shares; a volume above zero unmutes.
    pub fn set_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        let muted = volume <= 0. && self.volume.muted;
        PlayerVolume::set(PlayerVolume { volume, muted }, cx);
    }

    pub fn muted(&self) -> bool {
        self.volume.muted
    }

    pub fn set_muted(&mut self, muted: bool, cx: &mut Context<Self>) {
        PlayerVolume::set(
            PlayerVolume {
                muted,
                ..self.volume
            },
            cx,
        );
    }

    pub fn set_playback_rate(&mut self, rate: f32, cx: &mut Context<Self>) {
        self.speed = rate;
        if let Some(engine) = &self.engine {
            engine.set("speed", &rate.to_string());
        }
        cx.notify();
    }

    /// Fills the window with the player, or returns it to its place.
    pub fn toggle_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fullscreen = !self.fullscreen;
        if self.fullscreen != window.is_fullscreen() {
            window.toggle_fullscreen();
        }
        self.set_chrome_visible(true, cx);
        cx.notify();
    }

    /// Runs a keyboard shortcut (`handleVideoKeyCommand`); false when the key
    /// is not one. Hosts that keep focus elsewhere forward keys here.
    pub fn handle_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Escape closes the innermost layer: the settings menu, then
        // fullscreen.
        if keystroke.key == "escape" {
            if self.close_settings(cx) {
                return true;
            }
            if self.fullscreen {
                self.toggle_fullscreen(window, cx);
                return true;
            }
        }
        let Some(command) = keyboard::command(keystroke, self.horizontal_seek) else {
            return false;
        };
        match command {
            KeyCommand::TogglePlay => self.toggle_playback(cx),
            KeyCommand::SeekBy(delta) => self.seek_keep_playing(self.position() + delta, cx),
            KeyCommand::SeekTo(seconds) => {
                let target = if seconds.is_finite() {
                    seconds
                } else {
                    self.duration().unwrap_or(0.)
                };
                self.seek_keep_playing(target, cx)
            }
            KeyCommand::SeekPercent(fraction) => {
                let target = self.duration().unwrap_or(0.) * fraction;
                self.seek_keep_playing(target, cx)
            }
            KeyCommand::VolumeBy(delta) => self.set_volume(self.volume.volume + delta, cx),
            KeyCommand::ToggleMute => self.set_muted(!self.volume.muted, cx),
            KeyCommand::ToggleFullscreen => self.toggle_fullscreen(window, cx),
        }
        true
    }

    /// A seek from the chrome or the keyboard keeps playing if it was.
    fn seek_keep_playing(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let playing = self.playing;
        self.seek(seconds, cx);
        if playing && self.range_ended {
            self.play(cx);
        }
    }

    fn select_quality(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(quality) = self.qualities.iter().find(|quality| quality.id == id) else {
            return;
        };
        if self.quality.as_deref() == Some(id) {
            return;
        }
        self.quality = Some(quality.id.clone());
        self.source = quality.source.clone();
        let resume = (self.position(), self.playing);
        self.switching_quality = true;
        self.load(Some(resume), cx);
    }

    fn loop_file(&self) -> &'static str {
        if self.options.looped && self.options.range.is_none() {
            "inf"
        } else {
            "no"
        }
    }

    /// Loads `source`. A new media starts over from `initial_time`; a quality
    /// switch (`resume`) continues at the same point.
    fn load(&mut self, resume: Option<(f64, bool)>, cx: &mut Context<Self>) {
        self.status = Status::Loading;
        self.buffering = false;
        self.buffering_timer = None;
        self.cached_until = 0.;
        self.loaded_reported = false;
        let (position, play) = match resume {
            Some(resume) => resume,
            None => {
                self.media_duration = 0.;
                // The video size carries over: mpv reports width and height
                // only when they change, so a new file of the same size may
                // send neither, and frames need a size to render at.
                self.has_frame = false;
                self.poster_held = true;
                self.range_ended = false;
                self.watched = Watched::default();
                self.chrome = chrome::ChromeState::default();
                if self.playing {
                    self.playing = false;
                    cx.emit(PlayerEvent::PlayingChanged(false));
                }
                (self.options.initial_time.max(0.), self.options.autoplay)
            }
        };
        self.paused = !play;
        self.at_eof = false;
        self.media_time = self.to_media(position);
        let Some(engine) = &self.engine else {
            self.status = Status::Error(t("Video playback failed."));
            cx.notify();
            return;
        };
        engine.command(&["change-list", "http-header-fields", "clr", ""]);
        for (name, value) in &self.source.headers {
            engine.command(&[
                "change-list",
                "http-header-fields",
                "append",
                &format!("{name}: {value}"),
            ]);
        }
        engine.set("pause", if play { "no" } else { "yes" });
        engine.set("loop-file", self.loop_file());
        engine.set("speed", &self.speed.to_string());
        engine.set("volume", &self.volume.mpv_volume());
        engine.set("mute", if self.volume.muted { "yes" } else { "no" });
        engine.command(&[
            "loadfile",
            &self.source.url,
            "replace",
            "-1",
            &format!("start={:.3}", self.media_time),
        ]);
        cx.notify();
    }

    fn seek_media(&mut self, media: f64) {
        self.media_time = media;
        self.at_eof = false;
        if let Some(engine) = &self.engine {
            engine.command(&["seek", &format!("{media:.3}"), "absolute+exact"]);
        }
    }

    fn apply_volume(&mut self, cx: &mut Context<Self>) {
        let volume = PlayerVolume::get(cx);
        self.volume = volume;
        if let Some(engine) = &self.engine {
            engine.set("volume", &volume.mpv_volume());
            engine.set("mute", if volume.muted { "yes" } else { "no" });
        }
        cx.notify();
    }

    /// The timeline's length (`playbackDuration`): the hint, else the range
    /// within the media, else the media's own.
    fn playback_duration(&self) -> f64 {
        if let Some(hint) = self.options.duration_hint.filter(|hint| *hint > 0.) {
            return hint;
        }
        match self.options.range {
            None => self.media_duration,
            Some((start, end)) => {
                let end = if self.media_duration > 0. {
                    end.min(self.media_duration)
                } else {
                    end
                };
                (end - start.max(0.)).max(0.)
            }
        }
    }

    fn range_start(&self) -> f64 {
        self.options.range.map_or(0., |(start, _)| start.max(0.))
    }

    fn to_playback(&self, media: f64) -> f64 {
        let duration = self.playback_duration();
        let time = media - self.range_start();
        if duration > 0. {
            time.clamp(0., duration)
        } else {
            time.max(0.)
        }
    }

    fn to_media(&self, playback: f64) -> f64 {
        let duration = self.playback_duration();
        let clamped = if duration > 0. {
            playback.clamp(0., duration)
        } else {
            playback.max(0.)
        };
        self.range_start() + clamped
    }

    fn update_playing(&mut self, cx: &mut Context<Self>) {
        let playing = !self.paused
            && !self.at_eof
            && !matches!(self.status, Status::Error(_) | Status::Failed);
        if playing != self.playing {
            self.playing = playing;
            if playing {
                self.poster_held = false;
                self.schedule_chrome_hide(cx);
            } else {
                self.clear_chrome_hide();
                self.set_chrome_visible(true, cx);
            }
            cx.emit(PlayerEvent::PlayingChanged(playing));
        }
        cx.notify();
    }

    fn drain_events(&mut self, cx: &mut Context<Self>) {
        while let Some(event) = self.engine.as_ref().and_then(|engine| engine.next_event()) {
            self.apply_event(event, cx);
        }
    }

    fn apply_event(&mut self, event: engine::Event, cx: &mut Context<Self>) {
        use engine::{Event, Prop};
        match event {
            Event::FileLoaded => {
                self.status = Status::Ready;
                cx.notify();
            }
            Event::EndFile { error: true } => {
                // Step down one quality before giving up (`onMediaError`).
                let next = self
                    .quality
                    .as_ref()
                    .and_then(|id| self.qualities.iter().position(|quality| &quality.id == id))
                    .and_then(|index| self.qualities.get(index + 1))
                    .map(|quality| quality.id.clone());
                if let Some(next) = next {
                    self.select_quality(&next, cx);
                    return;
                }
                let message = t("Video playback failed.");
                self.status = if self.options.report_errors {
                    self.paused = true;
                    Status::Failed
                } else {
                    Status::Error(message.clone())
                };
                self.switching_quality = false;
                self.update_playing(cx);
                cx.emit(PlayerEvent::Error(message.to_string()));
            }
            Event::EndFile { error: false } => {}
            Event::Property(prop, value) => match prop {
                Prop::TimePos => {
                    let Some(time) = value.number() else { return };
                    let previous = self.position();
                    self.media_time = time;
                    self.on_time(previous, cx);
                }
                Prop::Duration => {
                    self.media_duration = value.number().unwrap_or(0.);
                    if let Some(duration) = self.duration()
                        && !self.loaded_reported
                    {
                        self.loaded_reported = true;
                        cx.emit(PlayerEvent::Loaded { duration });
                    }
                    cx.notify();
                }
                Prop::Pause => {
                    self.paused = value.flag();
                    self.update_playing(cx);
                }
                Prop::EofReached => {
                    self.at_eof = value.flag();
                    if self.at_eof {
                        self.on_media_end(cx);
                    }
                    self.update_playing(cx);
                }
                Prop::Width | Prop::Height => {
                    let (mut width, mut height) = self.video_size.unwrap_or((0., 0.));
                    let size = value.number().unwrap_or(0.);
                    if prop == Prop::Width {
                        width = size;
                    } else {
                        height = size;
                    }
                    self.video_size = Some((width, height));
                    cx.notify();
                }
                Prop::CacheTime => {
                    self.cached_until = value.number().unwrap_or(0.);
                    cx.notify();
                }
                Prop::PausedForCache => self.set_buffering(value.flag(), cx),
                Prop::Volume | Prop::Mute => {}
            },
        }
    }

    /// Debounced, so a brief refill never flickers the spinner.
    fn set_buffering(&mut self, buffering: bool, cx: &mut Context<Self>) {
        if !buffering {
            self.buffering_timer = None;
            if self.buffering {
                self.buffering = false;
                cx.notify();
            }
            return;
        }
        if self.buffering_timer.is_some() || self.buffering {
            return;
        }
        self.buffering_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            this.update(cx, |this, cx| {
                this.buffering_timer = None;
                this.buffering = true;
                cx.notify();
            })
            .ok();
        }));
    }

    fn on_time(&mut self, previous: f64, cx: &mut Context<Self>) {
        let position = self.position();
        let duration = self.duration().unwrap_or(0.);
        if self.playing && self.watched.record(previous, position, duration) {
            cx.emit(PlayThresholdReached);
        }
        // mpv knows nothing of the range: stop or loop at its end.
        if self.options.range.is_some()
            && !self.range_ended
            && duration > 0.
            && position >= duration - 0.01
        {
            if self.options.looped {
                self.seek_media(self.to_media(0.));
            } else {
                self.range_ended = true;
                self.pause(cx);
                cx.emit(PlayerEvent::Ended);
            }
        }
        let now = Instant::now();
        if self
            .last_time_update
            .is_none_or(|last| now.duration_since(last) >= TIME_UPDATE_INTERVAL)
        {
            self.last_time_update = Some(now);
            cx.emit(PlayerEvent::TimeUpdate(position));
        }
        cx.notify();
    }

    fn on_media_end(&mut self, cx: &mut Context<Self>) {
        if self.options.range.is_some() && self.options.looped {
            self.range_ended = false;
            self.play(cx);
            return;
        }
        if !self.range_ended {
            self.range_ended = true;
            cx.emit(PlayerEvent::TimeUpdate(self.position()));
            cx.emit(PlayerEvent::Ended);
        }
    }

    fn take_frame(&mut self, cx: &mut Context<Self>) {
        let Some(frame) = self.engine.as_ref().and_then(|engine| engine.take_frame()) else {
            return;
        };
        let Some(buffer) = image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels)
        else {
            return;
        };
        let image = Arc::new(RenderImage::new(smallvec![image::Frame::new(buffer)]));
        if let Some(previous) = self.frame.replace(image)
            && self.painted == Some(previous.id)
        {
            self.retired.push(previous);
        }
        self.switching_quality = false;
        if !self.has_frame {
            self.has_frame = true;
            cx.emit(PlayerEvent::FrameReady);
        }
        cx.notify();
    }

    /// The size frames render at: the video fitted into the player's device
    /// pixels, never above its own size (the GPU upscales for free).
    fn render_target(
        video: Option<(f64, f64)>,
        bounds: Bounds<Pixels>,
        scale: f32,
    ) -> Option<(u32, u32)> {
        let (video_width, video_height) = video.filter(|(w, h)| *w > 0. && *h > 0.)?;
        let box_width = f64::from(f32::from(bounds.size.width) * scale);
        let box_height = f64::from(f32::from(bounds.size.height) * scale);
        if box_width < 16. || box_height < 2. {
            return None;
        }
        let fit = (box_width / video_width)
            .min(box_height / video_height)
            .min(1.);
        let width = ((video_width * fit).round() as u32).max(2);
        let height = ((video_height * fit).round() as u32).max(2);
        Some((width, height))
    }
}

impl Focusable for VideoPlayer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for VideoPlayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stage = self.stage(cx);
        let root = div()
            .id("video-player")
            .key_context("VideoPlayer")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.handle_key(&event.keystroke, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(black());
        if !self.fullscreen {
            return root.child(stage);
        }
        // Fullscreen: the player covers the whole window, modals included,
        // while its place in the page stays black. Deferred draws paint by
        // priority, nested ones too, so it keeps the lowest: the settings
        // menu inside it must paint above it.
        let viewport = window.viewport_size();
        root.child(deferred(
            anchored()
                .position_mode(AnchoredPositionMode::Window)
                .position(point(px(0.), px(0.)))
                .child(
                    div()
                        .id("video-player-fullscreen")
                        .occlude()
                        .w(viewport.width)
                        .h(viewport.height)
                        .bg(black())
                        .child(stage),
                ),
        ))
    }
}

impl VideoPlayer {
    /// The media, its overlays, and the chrome.
    fn stage(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = cx.palette().clone();
        let controls = self.options.controls;
        let video = self.video_size;
        let target = self.engine.as_ref().map(engine::Engine::target);
        let retired = std::mem::take(&mut self.retired);
        self.painted = self.frame.as_ref().map(|frame| frame.id);
        let poster_visible = self.options.poster.is_some() && (self.poster_held || !self.has_frame);
        let placeholder = (!self.has_frame)
            .then_some(self.options.poster_blurhash.as_deref())
            .flatten()
            .and_then(|hash| images::blurhash(hash, cx));
        let poster = poster_visible
            .then_some(self.options.poster.as_deref())
            .flatten()
            .and_then(|url| images::remote(url, cx));

        div()
            .id("video-player-stage")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(black())
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if *hovered {
                    this.on_pointer_move(cx)
                } else {
                    this.on_pointer_leave(cx)
                }
            }))
            .on_mouse_move(cx.listener(|this, _: &MouseMoveEvent, _, cx| this.on_pointer_move(cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.focus.focus(window, cx)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if controls {
                    this.set_chrome_visible(true, cx);
                    this.toggle_playback(cx);
                } else {
                    cx.emit(PlayerEvent::VideoClick);
                }
            }))
            .child(
                canvas(
                    move |bounds, window, _| {
                        if let Some(target) = target {
                            target.set(Self::render_target(video, bounds, window.scale_factor()));
                        }
                    },
                    move |_, _, window, _| {
                        // These frames were painted last time and nothing
                        // paints them now: free their atlas space.
                        for image in retired {
                            let _ = window.drop_image(image);
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .when_some(placeholder, |this, image| {
                this.child(
                    img(image)
                        .absolute()
                        .size_full()
                        .object_fit(ObjectFit::Fill),
                )
            })
            .when_some(self.frame.clone(), |this, frame| {
                this.child(
                    img(frame)
                        .absolute()
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
            })
            .when_some(poster, |this, poster| {
                this.child(
                    img(poster)
                        .absolute()
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
            })
            .child(self.load_overlay(&p))
            .when(controls, |this| this.child(self.chrome_bar(cx)))
    }

    /// The spinner, quality-switch pill, or error (`LoadOverlay`).
    fn load_overlay(&self, p: &crate::theme::Palette) -> AnyElement {
        let overlay = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center();
        match &self.status {
            Status::Error(message) => overlay
                .child(
                    div()
                        .max_w(relative(0.8))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(p.border_strong)
                        .bg(p.surface_raised.opacity(0.95))
                        .fs_xs()
                        .text_color(p.foreground)
                        .shadow_md()
                        .child(message.clone()),
                )
                .into_any_element(),
            _ if self.switching_quality => overlay
                .bg(black().opacity(0.1))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded_full()
                        .border_1()
                        .border_color(white().opacity(0.15))
                        .bg(black().opacity(0.7))
                        .fs_xs()
                        .text_color(white())
                        .child(spinner(16., white()))
                        .child(t("Loading quality...")),
                )
                .into_any_element(),
            Status::Loading => overlay
                .child(spinner(20., p.foreground_muted))
                .into_any_element(),
            Status::Ready if self.buffering => overlay
                .child(spinner(20., p.foreground_muted))
                .into_any_element(),
            Status::Ready | Status::Failed => div().into_any_element(),
        }
    }
}
