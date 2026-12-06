# The Alloy desktop app for Linux: the native GPUI client with the capture
# runtime in-process, the OBS recorder sidecar with the OBS runtime it loads,
# FFmpeg for the capture library, and a desktop entry. Graphics drivers come
# from the system; nix/README.md lists what else has to.
{
  lib,
  rustPlatform,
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
  # Cargo resolves every workspace member, even when building two.
  members = map (member: ../. + "/${member}") (lib.importTOML ../Cargo.toml).workspace.members;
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
  pname = "alloy-desktop";
  inherit version;
  # The workspace and the notification sounds the host embeds. The server
  # and web app are left out, so changing them doesn't rebuild this.
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.intersection (lib.fileset.fromSource source) (
      lib.fileset.unions (
        [
          ../Cargo.toml
          ../Cargo.lock
          ../packages/desktop/assets
        ]
        ++ members
      )
    );
  };
  cargoLock.lockFile = ../Cargo.lock;
  cargoBuildFlags = [
    "--package"
    "alloy-recorder"
    "--package"
    "alloy-app"
  ];

  nativeBuildInputs = [
    pkg-config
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

  # The app finds the recorder, the OBS runtime and FFmpeg in `resources/`
  # beside its executable, which the link in bin/ resolves to. The agent is
  # moved, not linked: OBS starts its helpers, the muxer and the NVENC check,
  # from the folder of the running executable, which a link would resolve
  # away from.
  postInstall = ''
    app="$out/lib/alloy-desktop"
    resources="$app/resources"
    mkdir -p "$resources/agent" "$resources/ffmpeg"
    mv "$out/bin/alloy" "$app/alloy"
    ln -s "$app/alloy" "$out/bin/alloy-desktop"
    mv "$out/bin/alloy-agent" "$resources/agent/alloy-agent"
    ln -s ${alloy-obs-runtime}/bin/* "$resources/agent/"
    # The host hands the agent this folder; it loads libobs, its plugins and
    # libpipewire from there.
    ln -s ${alloy-obs-runtime} "$resources/obs-runtime"
    ln -s ${lib.getExe' ffmpeg-headless "ffmpeg"} ${lib.getExe' ffmpeg-headless "ffprobe"} "$resources/ffmpeg/"

    install -Dm644 ${../public/logo.png} "$out/share/icons/hicolor/512x512/apps/${appId}.png"
  '';

  # After the fixup shrank the run paths: the agent opens GLib by name for
  # the screen-sharing portal's main loop, and the app opens the windowing
  # and Vulkan libraries.
  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath [ glib ]} "$out/lib/alloy-desktop/resources/agent/alloy-agent"
    patchelf --add-rpath ${lib.makeLibraryPath runtimeLibraries} "$out/lib/alloy-desktop/alloy"
  '';

  meta = {
    description = "Alloy desktop app: a native client that records game clips with OBS";
    homepage = "https://github.com/zekurio/alloy";
    license = lib.licenses.mit;
    mainProgram = "alloy-desktop";
    platforms = [ "x86_64-linux" ];
  };
}
