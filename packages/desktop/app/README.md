# Alloy desktop app

`alloy-app` (binary `alloy`) is the desktop client. Instead of hosting the
server's web app, it draws the same UI with [GPUI](https://www.gpui.rs)
through gpui-kit, talks to the Alloy HTTP API directly, and runs the capture
runtime from [`host`](../host) in-process. The recorder stays in its own
process, `alloy-agent`. See [`..`](../README.md) for building, packaging, and
the recorder.

## Layout

- `main.rs` handles startup: single instance, `--action` and `--autostart`,
  the tray, and the updater. `app.rs` owns the `AppState` global and the root
  view: the connect screen or the shell, plus the modal layer.
- `connect.rs` is the connect screen and browser sign-in. `session.rs` keeps
  one session token per server. `preferences.rs` keeps saved servers and
  window state, and `paths.rs` the data folders.
- `api/` is the HTTP client (`Api`) and the response types. Endpoints live
  by area (`browse`, `clips`, `library`, `upload`, `account`, `admin`) as
  `impl Api` blocks.
- `desktop.rs` is the capture runtime: recording status, settings,
  shortcuts, and the capture library, with operations from
  `alloy-desktop`.
- `router.rs` defines the routes and history. `shell/` holds the header,
  search, the account menu, and the rail. `pages/` holds the feeds, games,
  profile, tag, the library, and the clip editors. `viewer/` and `player/`
  are the clip viewer and the libmpv video player.
- `upload/` is the upload center, its queue, and the editor. `settings/` holds
  the settings dialog and its user, desktop, and admin panels.
- `recording/`, `updater/`, `tray.rs`, `windows.rs`, `single_instance.rs`,
  `autostart.rs`, and `reactivate.rs` are the desktop shell's own pieces.
- `theme/` holds the palette, built-in and custom themes, and theme sync.
  `i18n.rs` translates, `format.rs` formats dates, counts, and sizes, and
  `images.rs` is the image cache.
- `ui/` holds the `@alloy/ui` primitives: text scale, buttons, menus, dialogs,
  form controls, and text fields. `components/` holds the larger shared
  pieces: clip cards, toolbars, the metadata form, pickers, and the trim
  bar.

## Conventions

- **The web app is the spec.** Each view reimplements a web component 1:1 at
  desktop width: structure, sizes, spacing, copy, states, and keyboard
  behavior. Doc comments name that component, for example
  ``/// `GameDetailPageInner` ``. Desktop-only views (the capture settings
  and local captures in the library and clip editor) have no web
  counterpart; build them from the same primitives. Mobile-only variants
  are out of scope.
- **Sizes.** The window's rem is 16px, so gpui's spacing helpers match
  Tailwind's: `gap_4()` is `gap-4`. Text sizes come from `ui::TextScale`
  (`fs_2xs()` through `fs_3xl()`), which pins each size's line height the way
  the web's theme does. The palette (`cx.palette()`) mirrors the web's CSS
  tokens.
- **Copy.** Strings are the web's English source strings:
  `t("Save")`, `tf("Hello {name}", ..)`, and `tp(count, ..)` look them up in
  the catalogs generated from `packages/i18n`, so translations stay shared.
  A string the catalogs don't have shows in English.
- **Icons.** Icons are the web's lucide release, rendered to
  `assets/icons/*.svg`. To add one, put its component name in `ICONS` in
  `scripts/generate-icons.mjs` and run that script.
- **Generated assets are committed.** Building never needs Node. Regenerate
  the catalogs and the bundled themes after changing their sources:

  ```sh
  pnpm --filter @alloy/i18n exec tsx ../desktop/app/scripts/generate-catalogs.ts
  pnpm --filter @alloy/i18n exec tsx ../desktop/app/scripts/generate-themes.ts
  node packages/desktop/app/scripts/generate-icons.mjs
  ```

- **Async work.** `runtime::io(future)` runs network and file work on
  tokio and hands the result back to a GPUI task. Views keep a generation
  counter so a stale response never lands in newer state.
- **Lists stay fresh.** After any clip change made through the app, call
  `pages::invalidate_clips`; after a game change, `pages::invalidate_games`.
  Lists observe `pages::ClipsRevision` and `pages::GamesRevision` and
  refetch. Pages are cached views, so a page redraws only when it notifies
  or the window refreshes. Changes to shared state call
  `cx.refresh_windows()`.
- **Errors are toasts.** A failed action shows as a toast
  (`ui::toast::error`), and its control goes back to idle so the user can
  retry. `ConfirmDialog` does this for its action. Field validation stays
  next to its field, and a page or section that fails to load shows its
  error state with a retry. Some web views show action errors inline; here
  they toast.

## Run

From the repository root, start a compatible Alloy server, then:

```sh
pnpm desktop:dev
```

It stages the recorder and its runtimes, then runs
`cargo run -p alloy-app`. The dev shell provides Rust, libmpv, fontconfig,
and the Wayland, X11, and Vulkan libraries GPUI opens. Without Nix, install
the same libraries and `pkg-config`.

The app finds the recorder in one of these places:

1. `ALLOY_NATIVE_ROOT`, when set.
2. `resources/` beside the executable, in installed builds.
3. `packages/desktop/resources`, which `pnpm desktop:dev` stages, during
   development.

FFmpeg comes from `resources/ffmpeg`, else from `PATH`, unless
`ALLOY_FFMPEG` and `ALLOY_FFPROBE` point elsewhere.

The flake packages the app as `.#alloy-desktop`. See
[`nix/README.md`](../../../nix/README.md#alloy-desktop).

Release builds check updates against the minisign public key in
`ALLOY_UPDATER_PUBLIC_KEY`, read at compile time. Without it, the updater
stays off.

## Storage and security

The app uses the former Electron app's folders (see
[Storage and logs](../README.md#storage-and-logs)), so settings, saved
servers, and the capture library carry over from it.

Session tokens live in `sessions.json` in the data folder. On Unix only the
user can read that file (mode 0600); on Windows the user profile protects
it. Tokens never reach logs.

Media requests to the selected server send the session as a cookie. Native
download targets come from the selected server and a validated clip id.

## Check

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
```

There are no automated UI tests yet. Check affected views against the web app
at the same window size, in both themes, and in their empty, loading, and
error states.
