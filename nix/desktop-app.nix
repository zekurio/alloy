# The native Alloy desktop app for Linux: the GPUI client with the capture
# runtime in-process, the OBS recorder sidecar with the OBS runtime it loads,
# FFmpeg for the capture library, and a desktop entry. It is a drop-in for the
# Electron package (`desktop.nix`): the same command, desktop entry, and data
# folders. Graphics drivers come from the system; nix/README.md lists what
# else has to.
{
  lib,
  rustPlatform,
  makeWrapper,
  makeDesktopItem,
  copyDesktopItems,
  pkg-config,
  alsa-lib,
  fontconfig,
  freetype,
  glib,
  libxkbcommon,
  libxcb,
  libx11,
  libxcursor,
  libxi,
  libxrandr,
  mpv-unwrapped,
  vulkan-loader,
  wayland,
  ffmpeg-headless,
  alloy-obs-runtime,
  version ? (builtins.fromJSON (builtins.readFile ../package.json)).version,
  source ? import ./source.nix {
    inherit lib;
    root = ../.;
  },
}:

let
  appId = "dev.zekurio.alloy";
  # GPUI opens these at runtime rather than linking them.
  runtimeLibraries = [
    wayland
    libxkbcommon
    vulkan-loader
    libxcb
    libx11
    libxcursor
    libxi
    libxrandr
  ];
in
rustPlatform.buildRustPackage {
  pname = "alloy-app";
  inherit version;
  # Every workspace member, which Cargo resolves even when building two, and
  # the notification sounds the host plays. The server and web app are left
  # out, so changing them doesn't rebuild this.
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.intersection (lib.fileset.fromSource source) (
      lib.fileset.unions [
        ../Cargo.toml
        ../Cargo.lock
        ../packages/desktop/app
        ../packages/desktop/assets
        ../packages/desktop/host
        ../packages/desktop/native
        ../packages/desktop/recorder
        ../packages/desktop/update-signer
      ]
    );
  };
  cargoLock.lockFile = ../Cargo.lock;
  cargoBuildFlags = [
    "--package"
    "alloy-agent"
    "--package"
    "alloy-app"
  ];

  nativeBuildInputs = [
    pkg-config
    makeWrapper
    copyDesktopItems
  ];
  # ALSA for the notification sounds, fontconfig and FreeType for text,
  # libmpv for playback.
  buildInputs = [
    alsa-lib
    fontconfig
    freetype
    libxkbcommon
    libxcb
    mpv-unwrapped
  ];
  # The workspace tests need FFmpeg and a display; CI runs them.
  doCheck = false;

  desktopItems = [
    (makeDesktopItem {
      # The shortcuts portal identifies Alloy by this name, which is also the
      # Wayland app id the window sets.
      name = appId;
      desktopName = "Alloy";
      comment = "Record and share game clips";
      exec = "alloy-desktop";
      icon = appId;
      startupWMClass = appId;
      categories = [
        "AudioVideo"
        "Recorder"
      ];
      # For desktops without the GlobalShortcuts portal: bind these to keys.
      actions = {
        clip = {
          name = "Save a clip";
          exec = "alloy-desktop --action clip";
        };
        screenshot = {
          name = "Take a screenshot";
          exec = "alloy-desktop --action screenshot";
        };
      };
    })
  ];

  # The app looks for the recorder in `resources/` beside its executable.
  # The agent is moved, not linked: OBS starts its muxer helper from the
  # folder of the running executable, which a link would resolve away from.
  postInstall = ''
    app="$out/lib/alloy-app"
    mkdir -p "$app/resources/agent"
    mv "$out/bin/alloy" "$app/alloy"
    mv "$out/bin/alloy-agent" "$app/resources/agent/alloy-agent"
    ln -s ${alloy-obs-runtime}/bin/obs-ffmpeg-mux "$app/resources/agent/obs-ffmpeg-mux"
    # The host hands the agent this folder; it loads libobs, its plugins and
    # libpipewire from there.
    ln -s ${alloy-obs-runtime} "$app/resources/obs-runtime"

    install -Dm644 ${../public/logo.png} "$out/share/icons/hicolor/512x512/apps/${appId}.png"

    makeWrapper "$app/alloy" "$out/bin/alloy-desktop" \
      --set-default ALLOY_FFMPEG ${lib.getExe' ffmpeg-headless "ffmpeg"} \
      --set-default ALLOY_FFPROBE ${lib.getExe' ffmpeg-headless "ffprobe"}
  '';

  # After the fixup shrank the run paths: the agent opens GLib by name for
  # the screen-sharing portal's main loop, and the app opens the windowing
  # and Vulkan libraries.
  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath [ glib ]} "$out/lib/alloy-app/resources/agent/alloy-agent"
    patchelf --add-rpath ${lib.makeLibraryPath runtimeLibraries} "$out/lib/alloy-app/alloy"
  '';

  meta = {
    description = "Alloy desktop app: a native client that records game clips with OBS";
    homepage = "https://github.com/zekurio/alloy";
    license = lib.licenses.mit;
    mainProgram = "alloy-desktop";
    platforms = [ "x86_64-linux" ];
  };
}
