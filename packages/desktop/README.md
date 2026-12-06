# Alloy desktop

The desktop app is a native client for an Alloy server, written in Rust:

- `app/` (`alloy-app`, binary `alloy`): the app, which draws the server's UI
  with GPUI and talks to its HTTP API; see [`app/README.md`](app/README.md).
- `host/` (`alloy-host`): the recorder client, server-synced game detection
  catalog cache, capture library and loopback media server, downloads, server
  checks, browser sign-in, update signature checks, and the host log. It knows
  nothing about windows; the app passes it folders and dialog results.
- `protocol/` (`alloy-protocol`): platform-neutral sidecar wire types, protocol
  constants, filename sanitizers, and settings helpers shared by the app, host,
  recorder, and game detector.
- `game-detection/` (`alloy-game-detection`): catalog schema and Windows/Linux
  process-to-game matcher (path suffixes, `>` basenames, command-line
  arguments, Steam AppIds, and manual allow/deny rules).
- `recorder/` (`alloy-recorder`, binary `alloy-agent`): the separate OBS
  recorder process.
- `update-signer/` (`alloy-update-signer`): release tooling that signs the
  installer for the update check; see `.github/RELEASING.md`.
- `scripts/` and `nsis/`: stage the recorder and its runtimes, build the
  app, and package the Windows installer. They use only Node's standard
  library.

Desktop capture records the selected display while game detection continues.
Saved clips and screenshots use the detected game's metadata and folder, or
`Desktop` when no game is detected. The game at save time determines the label
even if a replay spans a game switch; switching or closing games does not reset
the display replay buffer. Game capture still follows the game window and keeps
its game identity for replays saved during the post-close grace period.

## Recorder code

Shared wire types live in `protocol/src/{types,protocol,names,settings}.rs`
(`alloy-protocol`), and catalog matching in `game-detection/`
(`alloy-game-detection`). Keep both platform-neutral and free of OBS or OS FFI.

The agent process lives under `recorder/src/agent/`:

- `runtime.rs` dispatches requests and publishes status snapshots.
- `recorder/` owns capture state, output lifetime, replay files, and
  screenshots. Its state is private; the runtime calls its configure, status,
  tick, save, and shutdown methods.
- `obs/` loads libobs and configures sources and encoders. FFI declarations
  live in `obs/bindings.rs`; `obs/platform/` holds each platform's source ids,
  module list, and runtime layout. It does not depend on recorder state.
- `platform/` discovers games, displays, GPUs, and audio, meters audio levels,
  and hooks hotkeys: Win32, WASAPI, and COM on Windows, `/proc`, sysfs, and
  PipeWire in `platform/linux/`. It does not depend on the recorder or
  libobs.
- `game_matching.rs` watches the server-synced catalog file through
  `alloy-game-detection` and runs the matcher. `quality.rs` resolves
  resolution, frame rate, and bitrate.
- `events.rs` owns the protocol output; `time.rs` holds shared timestamp
  helpers.

Use Rust modules and explicit imports, not textual `include!` files or a shared
import prelude. Keep implementation types private to their owning module unless
a caller needs them.

### Linux recorder

The agent loads libobs from `ALLOY_OBS_RUNTIME_DIR`, an installed prefix with
`lib/libobs.so.0`, `lib/obs-plugins`, and `share/obs`, or from the system, and
only loads the libobs major its bindings were written for (32 today): libobs
has no stable ABI across majors, so another major counts as a failed candidate
and the error names the version it found and the major it supports. It opens
only the modules it needs, and only ones built with the libobs it
loaded: from that prefix and beside its libobs, or, with the system's libobs,
from beside it, `OBS_PLUGINS_PATH`, the system, or
`~/.config/obs-studio/plugins`. `nix build .#alloy-obs-runtime`
builds a matching prefix with only those modules, every plugin below, and
libpipewire.

- Game capture uses
  [obs-vkcapture](https://github.com/nowrep/obs-vkcapture), which captures
  Vulkan and OpenGL games directly on Wayland and X11. A game only connects
  when its Vulkan loader finds the layer and `OBS_VKCAPTURE=1` is set in its
  environment; OpenGL games need the `obs-gamecapture` wrapper. The source
  matches the name the layer reports: the Wine program's `comm` (its
  executable, cut to 15 bytes) for Proton games, the executable's file name
  for native ones. A game that sends no frames within two minutes falls back
  to display capture. Only one process can host obs-vkcapture at a time, so
  OBS Studio with the plugin and Alloy exclude each other.
- Display capture on Wayland goes through the screen-sharing portal (OBS's
  `linux-pipewire`). The dialog asks once; the portal's restore token is kept
  in the agent state folder, so later sessions reopen the chosen screen. The
  agent runs a GLib main loop for the portal's D-Bus replies. The buffer waits
  for the dialog as long as it takes. If the user cancels it, which OBS only
  logs, the buffer stops and the dialog doesn't reopen until the settings
  change or the agent restarts. On X11 it captures a RandR monitor with OBS's
  `linux-capture`, listed through `xrandr`.
- Audio goes through PipeWire with
  [obs-pipewire-audio-capture](https://github.com/dimtpap/obs-pipewire-audio-capture),
  which the agent requires, since OBS has no PipeWire audio of its own.
  Devices are keyed by node name, a sink for an output and a source for an
  input; the plugin reconnects to that name whenever the node appears, and
  follows the default device for `default`. Applications are matched by
  binary or, for Wine, by the application name Wine reports. The agent loads
  libpipewire like libobs, from the runtime prefix or the system, to list
  devices, defaults, and applications and to meter their levels. The plugin
  connects to a device once its node reports `audio.channels`; hardware
  devices always do, but a virtual sink made for testing needs it set.
- GPUs are DRM render nodes; the selected one is the VAAPI device. OBS's
  NVENC and QSV encoders work as on Windows.
- `ffmpeg_muxer` and `replay_buffer` start OBS's `obs-ffmpeg-mux`, and the
  NVENC encoder its `obs-nvenc-test` probe, from the agent's folder, so both
  have to be installed beside `alloy-agent`; `build-agent.mjs` links them.
  Protocol output goes to a private copy of stdout, since the muxer prints to
  the stdout it inherits.
- The agent registers no hotkeys, since Wayland gives applications no global
  key hook. The host binds the shortcuts instead; see
  [Global shortcuts on Linux](#global-shortcuts-on-linux).

The agent, libobs, and the graphics drivers must share one glibc. On NixOS,
build them from the same nixpkgs as the system. Games need obs-vkcapture's
layer, 32-bit too for 32-bit games, and the variable:

```nix
{
  hardware.graphics.extraPackages = [ pkgs.obs-studio-plugins.obs-vkcapture ];
  hardware.graphics.extraPackages32 = [
    pkgs.pkgsi686Linux.obs-studio-plugins.obs-vkcapture
  ];
  environment.sessionVariables.OBS_VKCAPTURE = "1";
}
```

## Capture library media work

`host/src/capture_library/` owns everything the host does to capture
files after the recorder writes them. Jobs are async functions; each one
starts its tools through `work.rs`, never through its own `Command`:

- `MediaWork` is the only ffmpeg/ffprobe runner. It bounds concurrent
  processes per lane (`Export` for export encodes and copies, `Finalize` for
  recorder post-processing, `Light` for frame grabs, `Probe` for ffprobe),
  cancels them when the library shuts down, and collapses concurrent
  requests for one job key (`exclusive`). Lanes don't share slots, so
  saving a clip never waits for an export.
  Manifest and file system calls in async jobs go through `spawn_blocking`,
  and temporary files are `TempFile`s, which delete themselves when a job
  fails or its future is dropped.
- `media.rs` probes captures, finalizes recorder post-processing, and
  exports. Exports avoid re-encoding: a selection covering a whole uploadable
  MP4 exports the capture itself, and a publish stream-copies a shorter
  selection from the keyframe before it and hands the selection to the server
  as an ingest trim, so the server's frame-exact cut is the only encode.
  Re-encoding is the fallback for codecs the server rejects and for
  keyframes more than 10 s before the selection. A replay tail is
  stream-copied from the keyframe before it too, so a shorter replay runs
  up to one keyframe interval (2 s in Alloy's recordings) longer than
  asked. Without a keyframe within 3 s, the tail is re-encoded to the exact
  length.
- `poster.rs` makes the thumbnail and BlurHash for videos and screenshots.
  Posters render in their own task. A new capture, import, or download is
  announced once its poster is done or after `POSTER_WAIT`; captures
  recovered at startup don't wait. The BlurHash lives in the manifest, and
  the loopback server creates a missing poster on first request. The
  renderer never decodes frames for thumbnails.

## Run

Requires Node 24, the pinned pnpm version, and Rust, and on Windows the C++
build tools (MSVC and the Windows SDK). Recording works on Windows and on
Linux (see [Linux](#linux)). Start a compatible Alloy server, then run from
the repository root:

```sh
pnpm desktop:obs:install --version 32.1.2   # Windows only
pnpm desktop:dev
```

`desktop:dev` builds the recorder, stages FFmpeg and libmpv on Windows, and
starts a debug build of the app with `cargo run -p alloy-app`. Debug builds
open a console window on Windows for their output; release builds don't.

The installer checks the OBS ZIP against a SHA-256 pinned in
`scripts/install-obs-runtime.mjs` (32.1.2 today), or against the digest GitHub
publishes with the release. It fails if neither is available. When you install
another version for local development, set `ALLOY_OBS_ALLOW_UNVERIFIED=1` to skip
the check; CI and release builds never should.

Enter the server origin serving both the web UI and `/api/*`. HTTP is allowed
only on loopback; other servers require HTTPS.

### Linux

The app runs and records on Linux. The flake packages it, with a NixOS
module for what a package can't set up; see
[`nix/README.md`](../../nix/README.md#alloy-desktop). See
[Linux recorder](#linux-recorder) for the OBS runtime and the plugins games
need. The host hands the agent `resources/obs-runtime`, or
`ALLOY_OBS_RUNTIME_DIR` when set; without libobs there, the agent uses the
system's OBS. The dev shell provides Rust and the libraries the app builds
against and opens. Without Nix, install `pkg-config` and the development
packages for ALSA, fontconfig, FreeType, xkbcommon, XCB, and libmpv; the
`clippy-linux` job in `.github/workflows/desktop.yml` lists Ubuntu's. On NixOS,
the app and the recorder load the system's graphics drivers, so both need a
glibc at least as new as the system's: when the flake's nixpkgs is older,
build them with your system's nixpkgs, or point `ALLOY_RECORDER_PATH` at an
agent built with it. Media tools come from `PATH` unless `ALLOY_FFMPEG` and
`ALLOY_FFPROBE` point elsewhere. Folders follow XDG: data and logs in
`~/.local/share/dev.zekurio.alloy`, caches in `~/.cache/dev.zekurio.alloy`.

### Global shortcuts on Linux

`host/src/global_shortcuts.rs` binds the clip and screenshot shortcuts through
the desktop's GlobalShortcuts portal; the Windows recorder hooks the keys
itself. At startup the app passes the app id (`dev.zekurio.alloy`) and the
translated descriptions. The host registers the id with
`org.freedesktop.host.portal.Registry`, since the portal refuses an app
without one and a terminal start has none, then creates a session and binds
`clip` and `screenshot` with the saved hotkeys as preferred triggers.

The registry only accepts an id whose desktop entry is installed. Packages
ship `dev.zekurio.alloy.desktop`; for `pnpm desktop:dev`, add one to
`~/.local/share/applications`. GLib only takes an entry whose `Exec` program
exists, so give it a real path:

```ini
[Desktop Entry]
Type=Application
Name=Alloy
Exec=/bin/sh -c "cd ~/src/alloy && pnpm desktop:dev"
NoDisplay=true
```

The desktop asks the user only for shortcut ids it hasn't seen, so binding on
every start is silent after the first. From then on the desktop owns the keys:
the settings show its trigger descriptions, and **Change shortcuts** opens its
own settings (`ConfigureShortcuts`, portal version 2). A press saves a clip or
a screenshot through the same path as `--action`. Without the portal (GNOME
before 48, most wlroots compositors) the settings say so, and a desktop
shortcut that runs the app with `--action clip` or `--action screenshot` is
the fallback.

## Build and check

```sh
pnpm desktop:build              # release app laid out in release/unpacked/
pnpm desktop:dist:win:installer # Windows: the installer and alloy-update.yml in release/
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked
```

`desktop:build` (`scripts/build-app.mjs`) builds `alloy` and the recorder in
release, stages them with OBS, FFmpeg, and on Windows libmpv, and lays the app
out as installed: the executable, `libmpv-2.dll` beside it on Windows, and
`resources/{agent,obs-runtime,ffmpeg}`. Set `ALLOY_UPDATER_PUBLIC_KEY` for a
build that checks for updates.

`pnpm desktop:build --timings` also writes cargo's timings report to
`target/cargo-timings/cargo-timing.html`, which works for any cargo command
given `--timings`. `node packages/desktop/scripts/cargo-timings.mjs [report]
[--top N]` digests it: the total, the chain of crates that set the build's
length, and the slowest crates. CI puts the digest in the job summary of the
Windows test and installer builds and uploads the report.

`desktop:dist:win:installer` then packs that folder with
`nsis/installer.nsi` (`scripts/build-installer.mjs`, which fetches a pinned
NSIS on Windows and uses `makensis` from `PATH` elsewhere) and writes
`alloy-update.yml`, the feed the updater reads; the release adds the
installer's signature to it. The installer installs for the current user,
without elevation. `/S` runs it silently, and the updater runs it as
`--updated /S --force-run`, which leaves the shortcuts as they are and starts
Alloy again. An open Alloy is closed first; an update waits for it to quit.
Uninstalling removes the login item, the updater cache, temporary files, and
`%LOCALAPPDATA%\dev.zekurio.alloy`, but not with `--updated`.

On Windows, `scripts/libmpv.mjs` downloads the pinned libmpv build and makes
its MSVC import library with Visual Studio's `lib.exe`. `app/build.rs` links
it and copies the DLL where `cargo run` and `cargo test` find it. Windows
builds link the C runtime statically (`.cargo/config.toml`), so `alloy.exe`
and `alloy-agent.exe` need no Visual C++ redistributable. The OBS runtime's
own `obs.dll` and `obs-ffmpeg-mux.exe` still do, and the installer doesn't
ship it.

The TypeScript unit tests have been removed; E2E testing is not configured
yet. A successful build does not validate recording or playback. For affected
flows, check on Windows:

- Login, cancellation, session refresh after restart, server switching, and
  incompatible-server rejection.
- Recording, screenshots, recorder crash recovery, and capture while in the tray.
- Desktop capture before starting a game, during a detected game, and after
  switching or closing it. Verify clip/screenshot game metadata and folders while
  the selected display and replay buffer stay unchanged.
- H.264, HEVC, and AV1 playback, seeking, editing, export, and upload.
- Thumbnails and BlurHash placeholders for new clips, screenshots, imports,
  and downloads.
- Installer setup, updates, and uninstall.

Never log or screenshot session tokens.

## Storage and logs

- `%APPDATA%\dev.zekurio.alloy`: settings, saved servers and their sessions,
  and the capture manifest.
- `%LOCALAPPDATA%\dev.zekurio.alloy`: caches, temporary media, and
  `logs\alloy-desktop.log`. Uninstalling removes it; the roaming folder and
  recordings stay.
- `%LOCALAPPDATA%\Programs\Alloy Desktop`: the app.
- `%USERPROFILE%\Videos\Alloy`: default recordings folder.
- `%TEMP%\Alloy\replay`: default replay buffer.

Open the host log through Settings > Desktop > App > Diagnostics > Open logs folder.
It includes the app's and the recorder's diagnostics, not server logs. Review
before sharing.

### Local themes

The app reads themes from a `themes` folder in its data folder:
`~/.local/share/dev.zekurio.alloy/themes` on Linux and
`%APPDATA%\dev.zekurio.alloy\themes` on Windows. It creates the folder at
startup, and **Open themes folder** in Settings > Appearance opens it.

Every `.json` file in that folder, but not its subfolders, is a theme in the
format Export writes and **Add theme** imports: `"version": 2`, a `name`, and
1 to 8 `variants`, each with `"appearance"` of `"light"` or `"dark"`, an
optional `name`, and `colors` keyed by role. Missing colors are derived. A
file can be at most 256 KB.

```json
{
  "version": 2,
  "name": "Aurora",
  "variants": [
    {
      "appearance": "light",
      "colors": { "background": "#f7f8fb", "accent": "#0369a1" }
    },
    {
      "name": "Midnight",
      "appearance": "dark",
      "colors": { "background": "#10131a", "accent": "#7dd3fc" }
    }
  ]
}
```

Local themes follow the account's themes in Settings > Appearance and exist on
this device only. The app doesn't edit them: save the file, and it reads the
folder again when the files change. **Duplicate** copies one into the account,
where it can be edited and reaches the web app. Files that don't load are
listed below the theme cards with the reason.

A local theme's id comes from its file name: `local-` and the name without
`.json` or `.alloy-theme.json`, as a lowercase slug. Renaming the file makes
it a different theme. A local theme syncs like any other choice while **Sync
across devices** is on; a device without a file of the same name shows Alloy
instead.
