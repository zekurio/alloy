#!/usr/bin/env bash
# Installs the apt packages build-obs-runtime.sh and
# smoke-test-linux-recorder.mjs need on a stock Ubuntu 24.04 x86_64 machine.
#
# This is deliberately separate from the build so the dependency step is
# reviewable and can be skipped in a pre-provisioned image. It needs root; run
# it directly as root or through sudo, or let it add sudo itself.
#
# The list mirrors OBS's own .github/scripts/utils.zsh/setup_ubuntu, minus the
# UI, browser, scripting, VLC, and 32-bit packages, plus ALSA for the agent's
# notification sounds, the tools for the portable runner (patchelf, zstd),
# and the Xvfb/Mesa smoke test.
set -euo pipefail

if [ "$(id -u)" -eq 0 ]; then
  apt=(apt-get)
else
  apt=(sudo apt-get)
fi

"${apt[@]}" update

"${apt[@]}" install -y --no-install-recommends \
  build-essential \
  cmake \
  ninja-build \
  nasm \
  pkg-config \
  extra-cmake-modules \
  git \
  patchelf \
  zstd \
  libglib2.0-dev \
  libasound2-dev \
  libcurl4-openssl-dev \
  libjansson-dev \
  uuid-dev \
  zlib1g-dev \
  libsimde-dev \
  uthash-dev \
  libx11-dev \
  libx11-xcb-dev \
  libxau-dev \
  libxdmcp-dev \
  libxcb1-dev \
  libxcb-randr0-dev \
  libxcb-shm0-dev \
  libxcb-xinerama0-dev \
  libxcb-composite0-dev \
  libxcb-xfixes0-dev \
  libxcb-xinput-dev \
  libxinerama-dev \
  libxkbcommon-dev \
  libwayland-dev \
  libwayland-bin \
  libgl-dev \
  libglx-dev \
  libegl-dev \
  libgles-dev \
  libopengl-dev \
  libglvnd-dev \
  libvulkan-dev \
  libdrm-dev \
  libpci-dev \
  libva-dev \
  libpipewire-0.3-dev \
  libspa-0.2-dev \
  libx264-dev \
  libmbedtls-dev \
  libvpl-dev \
  libvpl2 \
  libffmpeg-nvenc-dev \
  xvfb \
  xauth \
  libgl1-mesa-dri \
  libglx-mesa0 \
  libegl-mesa0 \
  mesa-utils
