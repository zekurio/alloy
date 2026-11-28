#!/usr/bin/env bash
# Builds the portable OBS runtime for the Linux recorder: a pinned, minimal
# libobs with only the modules the agent opens, the two third-party capture
# plugins, and the shared libraries a desktop cannot be assumed to have.
#
#   build-obs-runtime.sh OUTPUT_PREFIX WORK_DIRECTORY
#
# OUTPUT_PREFIX gets the runtime layout the agent searches
# (recorder/src/agent/obs/platform/linux.rs):
#
#   lib/libobs.so.0
#   lib/libobs-opengl.so*
#   lib/libobs-frontend-api.so*
#   lib/obs-plugins/<module>.so
#   lib/<bundled dependencies>
#   share/obs/libobs/
#   share/obs/obs-plugins/<module>/
#   bin/obs-ffmpeg-mux
#   bin/obs-nvenc-test
#   share/obs/alloy-runtime-pins.txt
#
# WORK_DIRECTORY holds the source checkouts and build trees; it is safe to
# delete after a successful build. Neither path has to exist beforehand.
#
# Run install-build-deps.sh once on a fresh Ubuntu 24.04 machine first. This
# script is bash and standard tools only; it does not use Node or Nix.
#
# Every source is cloned at the tag recorded in pins.conf and then checked out
# at the recorded commit, so a moved tag fails the build instead of silently
# producing a different runtime.
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=pins.conf
# shellcheck disable=SC1091
source "$script_dir/pins.conf"

pins_file="$script_dir/pins.conf"
modules_file="$script_dir/runtime-modules.txt"
exclusions_file="$script_dir/exclusions.txt"
obs_patch="$script_dir/obs-plugins-only.patch"

OBS_REPOSITORY="https://github.com/obsproject/obs-studio.git"
OBS_VKCAPTURE_REPOSITORY="https://github.com/nowrep/obs-vkcapture.git"
OBS_PIPEWIRE_AUDIO_REPOSITORY="https://github.com/dimtpap/obs-pipewire-audio-capture.git"
FFMPEG_REPOSITORY="https://github.com/FFmpeg/FFmpeg.git"

usage() {
  cat >&2 <<'EOF'
usage: build-obs-runtime.sh OUTPUT_PREFIX WORK_DIRECTORY

Builds the OBS runtime the Alloy Linux recorder loads into OUTPUT_PREFIX.
WORK_DIRECTORY is scratch space for the source checkouts and build trees.
EOF
  exit 2
}

log() { printf '==> %s\n' "$*"; }
fail() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

require_command() {
  command -v "$1" >/dev/null 2>&1 || fail "$1 is required; run install-build-deps.sh"
}

[ "$#" -eq 2 ] || usage
[ "$(uname -m)" = "x86_64" ] ||
  fail "the runtime is 64-bit x86_64 only; this machine is $(uname -m)"

prefix=$1
work=$2
case "$prefix" in /*) ;; *) prefix="$PWD/$prefix" ;; esac
case "$work" in /*) ;; *) work="$PWD/$work" ;; esac
[ "$prefix" != "/" ] || fail "refusing to use / as the output prefix"
[ "$prefix" != "$work" ] ||
  fail "the output prefix and the work directory must be different"

for var in OBS_TAG OBS_COMMIT OBS_VKCAPTURE_TAG OBS_VKCAPTURE_COMMIT \
  OBS_PIPEWIRE_AUDIO_TAG OBS_PIPEWIRE_AUDIO_COMMIT FFMPEG_TAG FFMPEG_COMMIT; do
  [ -n "${!var:-}" ] || fail "pins.conf does not set $var"
done

require_command git
require_command cmake
require_command ninja
require_command make
require_command pkg-config
require_command patchelf
require_command readelf
require_command ldd
require_command strip
require_command sha256sum
require_command nproc

jobs=${JOBS:-$(nproc)}
case "$jobs" in
  '' | *[!0-9]*) fail "JOBS must be a positive integer" ;;
esac
[ "$jobs" -gt 0 ] || fail "JOBS must be a positive integer"

rm -rf "$prefix"
mkdir -p "$prefix" "$work"

read_list() {
  awk '{ sub(/#.*/, ""); gsub(/^[ \t]+|[ \t]+$/, ""); if ($0 != "") print }' "$1"
}

pins_fingerprint() {
  cat "$pins_file" "$script_dir/build-obs-runtime.sh" \
    "$script_dir/install-build-deps.sh" "$modules_file" "$exclusions_file" \
    "$obs_patch" | sha256sum | cut -d' ' -f1
}

# check_out_pinned NAME REPOSITORY TAG COMMIT DESTINATION
#
# Fetches only the tag (shallow), verifies the tag still peels to COMMIT, and
# detaches HEAD at COMMIT. A moved or deleted tag fails the build.
check_out_pinned() {
  local name=$1 repository=$2 tag=$3 commit=$4 destination=$5
  local actual

  log "Fetching $name $tag"
  rm -rf "$destination"
  mkdir -p "$destination"
  git -C "$destination" init -q
  git -C "$destination" remote add origin "$repository"
  if ! git -C "$destination" fetch -q --depth 1 origin "refs/tags/$tag:refs/tags/$tag"; then
    fail "$name: could not fetch tag $tag from $repository"
  fi

  actual=$(git -C "$destination" rev-parse "refs/tags/$tag^{commit}")
  if [ "$actual" != "$commit" ]; then
    fail "$name: tag $tag points at $actual, but pins.conf pins $commit"
  fi

  git -C "$destination" checkout -q --detach "$commit"
  actual=$(git -C "$destination" rev-parse HEAD)
  [ "$actual" = "$commit" ] || fail "$name: checked out $actual instead of $commit"
  log "Checked out $name at $commit"
}

build_ffmpeg() {
  local source="$work/ffmpeg-src"
  local build="$work/ffmpeg-build"
  local out="$work/ffmpeg"

  check_out_pinned FFmpeg "$FFMPEG_REPOSITORY" "$FFMPEG_TAG" "$FFMPEG_COMMIT" "$source"
  rm -rf "$build" "$out"
  mkdir -p "$build"

  # Ubuntu's libavcodec links the distro's whole optional codec set (librsvg,
  # GLib, GnuTLS, ...), which cannot be bundled without a second GLib. Build
  # only what the recorder uses: AAC encoding, VAAPI encoding, MP4 muxing,
  # native H.264/HEVC/AV1 decode for libobs's media paths, and file I/O.
  # --enable-vaapi-drm is not a configure option: FFmpeg detects libva-drm
  # automatically when vaapi is enabled, which is why the checks below read
  # FFmpeg's generated config headers.
  log "Configuring FFmpeg $FFMPEG_TAG"
  (
    cd "$build"
    "$source/configure" \
      --prefix="$out" \
      --enable-shared \
      --disable-static \
      --disable-everything \
      --enable-avcodec \
      --enable-avdevice \
      --enable-avfilter \
      --enable-avformat \
      --enable-avutil \
      --enable-swresample \
      --enable-swscale \
      --enable-encoder=aac,h264_vaapi,hevc_vaapi,av1_vaapi \
      --enable-decoder=aac,h264,hevc,av1 \
      --enable-parser=aac,h264,hevc,av1 \
      --enable-demuxer=mov \
      --enable-muxer=mp4,mov \
      --enable-protocol=file,pipe \
      --enable-vaapi \
      --disable-autodetect \
      --disable-bzlib \
      --disable-cuda \
      --disable-debug \
      --disable-doc \
      --disable-iconv \
      --disable-lzma \
      --disable-network \
      --disable-nvenc \
      --disable-opencl \
      --disable-programs \
      --disable-sdl2 \
      --disable-vdpau \
      --disable-vulkan \
      --disable-xlib \
      --disable-zlib
  )

  grep -q '^#define HAVE_VAAPI_DRM 1$' "$build/config.h" ||
    fail "FFmpeg did not find libva-drm; install libva-dev"
  grep -q '^#define CONFIG_AAC_ENCODER 1$' "$build/config_components.h" ||
    fail "FFmpeg did not enable the AAC encoder"
  grep -q '^#define CONFIG_H264_VAAPI_ENCODER 1$' "$build/config_components.h" ||
    fail "FFmpeg did not enable the H.264 VAAPI encoder"
  grep -q '^#define CONFIG_HEVC_VAAPI_ENCODER 1$' "$build/config_components.h" ||
    fail "FFmpeg did not enable the HEVC VAAPI encoder"
  grep -q '^#define CONFIG_AV1_VAAPI_ENCODER 1$' "$build/config_components.h" ||
    fail "FFmpeg did not enable the AV1 VAAPI encoder"
  grep -q '^#define CONFIG_MP4_MUXER 1$' "$build/config_components.h" ||
    fail "FFmpeg did not enable the MP4 muxer"

  log "Building FFmpeg"
  make -C "$build" -j"$jobs"
  make -C "$build" install

  [ -f "$out/lib/libavcodec.so" ] || fail "FFmpeg did not install libavcodec"
}

build_obs() {
  local source="$work/obs-src"
  local build="$work/obs-build"
  local install="$work/obs-install"

  check_out_pinned "OBS Studio" "$OBS_REPOSITORY" "$OBS_TAG" "$OBS_COMMIT" "$source"
  log "Reducing OBS's plugin list"
  git -C "$source" apply "$obs_patch"

  rm -rf "$build" "$install"

  # The kept modules are named in runtime-modules.txt. The options below turn
  # off everything with its own switch; obs-plugins-only.patch removes the
  # subdirectories that have no switch (image-source, obs-filters,
  # obs-transitions, rtmp-services, text-freetype2) and the browser and
  # websocket submodules. ENABLE_FRONTEND=OFF skips the Qt UI but still builds
  # frontend/api, which is what obs-vkcapture links.
  log "Configuring OBS Studio $OBS_TAG"
  PKG_CONFIG_PATH="$work/ffmpeg/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}" \
    CMAKE_PREFIX_PATH="$work/ffmpeg${CMAKE_PREFIX_PATH:+;$CMAKE_PREFIX_PATH}" \
    cmake -S "$source" -B "$build" -G Ninja \
      -DCMAKE_BUILD_TYPE=Release \
      -DCMAKE_INSTALL_PREFIX="$install" \
      -DCMAKE_INSTALL_BINDIR=bin \
      -DCMAKE_INSTALL_LIBDIR=lib \
      -DCMAKE_INSTALL_DATAROOTDIR=share \
      -DCMAKE_COMPILE_WARNING_AS_ERROR=OFF \
      -DOBS_VERSION_OVERRIDE="$OBS_TAG" \
      -DENABLE_RELOCATABLE=ON \
      -DENABLE_UI=OFF \
      -DENABLE_FRONTEND=OFF \
      -DENABLE_SCRIPTING=OFF \
      -DENABLE_BROWSER=OFF \
      -DENABLE_VLC=OFF \
      -DENABLE_AJA=OFF \
      -DENABLE_DECKLINK=OFF \
      -DENABLE_ALSA=OFF \
      -DENABLE_JACK=OFF \
      -DENABLE_PULSEAUDIO=OFF \
      -DENABLE_V4L2=OFF \
      -DENABLE_FREETYPE=OFF \
      -DENABLE_VST=OFF \
      -DENABLE_WEBRTC=OFF \
      -DENABLE_LIBFDK=OFF \
      -DENABLE_NEW_MPEGTS_OUTPUT=OFF \
      -DENABLE_PIPEWIRE=ON \
      -DENABLE_NVENC=ON \
      -DENABLE_QSV11=ON \
      -DENABLE_WAYLAND=ON \
      -DENABLE_HEVC=ON \
      -DENABLE_TEST_INPUT=OFF \
      -DENABLE_CCACHE=OFF \
      -DENABLE_COMPILER_TRACE=OFF

  log "Building OBS Studio"
  cmake --build "$build" --parallel "$jobs"
  log "Installing OBS Studio"
  cmake --install "$build"

  [ -f "$install/lib/libobs.so.0" ] || fail "OBS did not install libobs.so.0"
  [ -n "$(find "$install/lib" -maxdepth 1 -name 'libobs-opengl.so*' -print -quit)" ] ||
    fail "OBS did not install libobs-opengl"
  [ -f "$install/lib/libobs-frontend-api.so.0" ] ||
    fail "OBS did not install libobs-frontend-api"
  [ -x "$install/bin/obs-ffmpeg-mux" ] || fail "OBS did not install obs-ffmpeg-mux"
  [ -x "$install/bin/obs-nvenc-test" ] || fail "OBS did not install obs-nvenc-test"
}

build_vkcapture() {
  local source="$work/vkcapture-src"
  local build="$work/vkcapture-build"
  local install="$work/vkcapture-install"

  check_out_pinned obs-vkcapture "$OBS_VKCAPTURE_REPOSITORY" \
    "$OBS_VKCAPTURE_TAG" "$OBS_VKCAPTURE_COMMIT" "$source"

  rm -rf "$build" "$install"

  # obs-vkcapture links obs-frontend-api by its bare library name. Point the
  # module linker at the OBS install, and make libobs available through its
  # CMake package.
  log "Configuring obs-vkcapture $OBS_VKCAPTURE_TAG"
  cmake -S "$source" -B "$build" -G Ninja \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX="$install" \
    -DCMAKE_INSTALL_BINDIR=bin \
    -DCMAKE_INSTALL_LIBDIR=lib \
    -DCMAKE_INSTALL_DATAROOTDIR=share \
    -DCMAKE_PREFIX_PATH="$work/obs-install" \
    -DCMAKE_MODULE_LINKER_FLAGS="-L$work/obs-install/lib -Wl,-rpath-link,$work/obs-install/lib" \
    -Dlibobs_DIR="$work/obs-install/lib/cmake/libobs" \
    -DBUILD_PLUGIN=ON

  log "Building obs-vkcapture"
  cmake --build "$build" --parallel "$jobs"
  cmake --install "$build"

  [ -f "$install/lib/obs-plugins/linux-vkcapture.so" ] ||
    fail "obs-vkcapture did not install linux-vkcapture.so"
}

build_pipewire_audio() {
  local source="$work/pipewire-audio-src"
  local build="$work/pipewire-audio-build"
  local install="$work/pipewire-audio-install"

  check_out_pinned obs-pipewire-audio-capture "$OBS_PIPEWIRE_AUDIO_REPOSITORY" \
    "$OBS_PIPEWIRE_AUDIO_TAG" "$OBS_PIPEWIRE_AUDIO_COMMIT" "$source"

  rm -rf "$build" "$install"

  # LEGACY=ON is the OBS 28 through 32 layout: lib/obs-plugins and
  # share/obs/obs-plugins. Without it 1.2.x installs for OBS 33+.
  log "Configuring obs-pipewire-audio-capture $OBS_PIPEWIRE_AUDIO_TAG"
  cmake -S "$source" -B "$build" -G Ninja \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX="$install" \
    -DCMAKE_INSTALL_BINDIR=bin \
    -DCMAKE_INSTALL_LIBDIR=lib \
    -DCMAKE_INSTALL_DATAROOTDIR=share \
    -DCMAKE_PREFIX_PATH="$work/obs-install" \
    -Dlibobs_DIR="$work/obs-install/lib/cmake/libobs" \
    -DLEGACY=ON

  log "Building obs-pipewire-audio-capture"
  cmake --build "$build" --parallel "$jobs"
  cmake --install "$build"

  [ -f "$install/lib/obs-plugins/linux-pipewire-audio.so" ] ||
    fail "obs-pipewire-audio-capture did not install linux-pipewire-audio.so"
}

assemble_runtime() {
  local obs_install="$work/obs-install"
  local vkcapture_install="$work/vkcapture-install"
  local pipewire_audio_install="$work/pipewire-audio-install"
  local module

  log "Assembling the runtime layout in $prefix"
  mkdir -p "$prefix/lib/obs-plugins" \
    "$prefix/share/obs/obs-plugins" \
    "$prefix/bin"

  # libobs, its graphics module, and the frontend API obs-vkcapture links.
  cp -a "$obs_install/lib/"libobs.so* "$prefix/lib/"
  cp -a "$obs_install/lib/"libobs-opengl.so* "$prefix/lib/"
  cp -a "$obs_install/lib/"libobs-frontend-api.so* "$prefix/lib/"
  cp -a "$obs_install/share/obs/libobs" "$prefix/share/obs/"

  # The OBS modules, and their data folders when a module has one.
  while IFS= read -r module; do
    if [ -f "$obs_install/lib/obs-plugins/$module.so" ]; then
      cp -a "$obs_install/lib/obs-plugins/$module.so" "$prefix/lib/obs-plugins/"
      if [ -d "$obs_install/share/obs/obs-plugins/$module" ]; then
        cp -a "$obs_install/share/obs/obs-plugins/$module" \
          "$prefix/share/obs/obs-plugins/"
      fi
    fi
  done < <(read_list "$modules_file")

  # The two third-party plugins and their locale data.
  cp -a "$vkcapture_install/lib/obs-plugins/linux-vkcapture.so" \
    "$prefix/lib/obs-plugins/"
  cp -a "$vkcapture_install/share/obs/obs-plugins/linux-vkcapture" \
    "$prefix/share/obs/obs-plugins/"
  cp -a "$pipewire_audio_install/lib/obs-plugins/linux-pipewire-audio.so" \
    "$prefix/lib/obs-plugins/"
  cp -a "$pipewire_audio_install/share/obs/obs-plugins/linux-pipewire-audio" \
    "$prefix/share/obs/obs-plugins/"

  # The helpers OBS starts from the running executable's folder.
  cp -a "$obs_install/bin/obs-ffmpeg-mux" "$obs_install/bin/obs-nvenc-test" \
    "$prefix/bin/"

  # Our minimal FFmpeg, with its symlinks, beside libobs.
  cp -a "$work/ffmpeg/lib/"lib*.so* "$prefix/lib/"

  for module in $(read_list "$modules_file"); do
    [ -f "$prefix/lib/obs-plugins/$module.so" ] ||
      fail "the runtime is missing module $module"
  done
}

is_excluded() {
  local name=$1 pattern
  for pattern in "${exclusion_patterns[@]}"; do
    # shellcheck disable=SC2254 # the patterns intentionally contain globs
    case "$name" in $pattern) return 0 ;; esac
  done
  return 1
}

# Copies every non-excluded shared-library dependency of the runtime's ELF
# files into lib/, recursively. main then gives every ELF file a relative run
# path. A dependency that is neither in the prefix nor excluded is a build
# failure: the runtime would not load on a desktop.
bundle_dependencies() {
  local -a queue=()
  local -A seen_path=()
  local file line name path index=0
  local -a missing=()
  local -a bundled=()

  mapfile -t exclusion_patterns < <(read_list "$exclusions_file")
  [ "${#exclusion_patterns[@]}" -gt 0 ] || fail "$exclusions_file is empty"

  # Sort the starting files so the bundled list is stable between runs.
  while IFS= read -r -d '' file; do
    queue+=("$file")
  done < <(find "$prefix/lib" "$prefix/bin" -type f -print0 | sort -z)

  while [ "$index" -lt "${#queue[@]}" ]; do
    file=${queue[$index]}
    index=$((index + 1))
    [ -n "${seen_path[$file]:-}" ] && continue
    seen_path["$file"]=1

    readelf -h "$file" >/dev/null 2>&1 || continue

    # LD_LIBRARY_PATH makes the prefix's own siblings resolvable before the
    # final run-path rewrite; anything still missing is a real gap.
    while IFS= read -r line; do
      case "$line" in
        *"=> not found")
          name=${line%% => not found}
          name=${name//[[:space:]]/}
          name=${name##*/}
          if ! is_excluded "$name"; then
            missing+=("$name (needed by ${file#"$prefix/"})")
          fi
          ;;
        *"=> "*)
          name=${line%% =>*}
          name=${name//[[:space:]]/}
          # ldd prints an executable's interpreter as a path => path pair;
          # match and copy by basename like every other line.
          name=${name##*/}
          path=${line#*=> }
          path=${path%% (*}
          if is_excluded "$name"; then
            continue
          fi
          if [ -e "$prefix/lib/$name" ]; then
            continue
          fi
          [ -f "$path" ] || fail "cannot copy $name: $path does not exist"
          cp -L "$path" "$prefix/lib/$name"
          queue+=("$prefix/lib/$name")
          bundled+=("$name")
          ;;
      esac
    done < <(LD_LIBRARY_PATH="$prefix/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
      ldd "$file" 2>/dev/null || true)
  done

  if [ "${#missing[@]}" -gt 0 ]; then
    printf 'error: unresolved shared-library dependencies:\n' >&2
    printf '  %s\n' "${missing[@]}" >&2
    exit 1
  fi

  # Refuse to ship a library the exclusion list says must come from the host.
  for file in "$prefix/lib/"*.so*; do
    [ -f "$file" ] || continue
    name=$(basename "$file")
    if is_excluded "$name"; then
      fail "$name is on the exclusion list but was bundled"
    fi
  done

  log "Bundled ${#bundled[@]} shared libraries"
  if [ "${#bundled[@]}" -gt 0 ]; then
    printf '    %s\n' "${bundled[@]}"
  fi
}

set_run_paths() {
  local dir=$1 run_path=$2 file

  while IFS= read -r -d '' file; do
    readelf -h "$file" >/dev/null 2>&1 || continue
    readelf -d "$file" >/dev/null 2>&1 || continue
    patchelf --set-rpath "$run_path" "$file"
  done < <(find "$dir" -type f -print0)
}

write_manifest() {
  local fingerprint=$1
  local manifest="$prefix/share/obs/alloy-runtime-pins.txt"

  mkdir -p "$prefix/share/obs"
  cat >"$manifest" <<EOF
# Pins and layout of the Alloy recorder's portable OBS runtime.
# Built by packages/desktop/scripts/linux/build-obs-runtime.sh.
obs_tag=$OBS_TAG
obs_commit=$OBS_COMMIT
obs_vkcapture_tag=$OBS_VKCAPTURE_TAG
obs_vkcapture_commit=$OBS_VKCAPTURE_COMMIT
obs_pipewire_audio_tag=$OBS_PIPEWIRE_AUDIO_TAG
obs_pipewire_audio_commit=$OBS_PIPEWIRE_AUDIO_COMMIT
ffmpeg_tag=$FFMPEG_TAG
ffmpeg_commit=$FFMPEG_COMMIT
architecture=$(uname -m)
build_fingerprint=$fingerprint
EOF

  printf '%s\n' "$fingerprint" >"$prefix/.alloy-runtime-complete"
}

strip_symbols() {
  local file

  # Keep the runtime small, but only strip files that have a symbol table;
  # stripping the wrong kind of file would break the runtime.
  while IFS= read -r -d '' file; do
    readelf -h "$file" >/dev/null 2>&1 || continue
    strip --strip-unneeded "$file" 2>/dev/null || true
  done < <(find "$prefix/lib" "$prefix/bin" -type f -print0)
}

main() {
  local fingerprint
  fingerprint=$(pins_fingerprint)

  log "Runtime prefix: $prefix"
  log "Work directory: $work"
  log "Pins fingerprint: $fingerprint"

  build_ffmpeg
  build_obs
  build_vkcapture
  build_pipewire_audio
  assemble_runtime
  bundle_dependencies

  # Copied packages (and a restored cache) can be read-only; patchelf and
  # strip need to write to every file they touch.
  chmod -R u+w "$prefix"

  # Dependencies are in place; make every file find its siblings wherever the
  # tarball is unpacked, then shrink the result. The staged agent gets its own
  # run path from stage-linux-recorder.mjs because its helpers move beside it.
  # shellcheck disable=SC2016 # $ORIGIN is patchelf's placeholder, not a shell variable
  set_run_paths "$prefix/lib" '$ORIGIN'
  # shellcheck disable=SC2016
  set_run_paths "$prefix/lib/obs-plugins" '$ORIGIN/..'
  # shellcheck disable=SC2016
  set_run_paths "$prefix/bin" '$ORIGIN/../lib'
  strip_symbols

  write_manifest "$fingerprint"

  log "Runtime ready: $prefix"
  du -sh "$prefix"
}

main "$@"
