# Portable Linux recorder runtime

These scripts build the OBS runtime the Linux `alloy-agent` loads without Nix.
`pins.conf` names the OBS, obs-vkcapture, obs-pipewire-audio-capture, and
FFmpeg releases; every build checks out the recorded commit and fails if a tag
has moved. The runtime is 64-bit x86_64 only.

```sh
# Once on a fresh Ubuntu 24.04 machine.
packages/desktop/scripts/linux/install-build-deps.sh

# Build the prefix and package the recorder.
packages/desktop/scripts/linux/build-obs-runtime.sh \
  packages/desktop/.cache/linux-obs-runtime /tmp/alloy-obs-build
pnpm desktop:dist:linux:recorder --obs-runtime packages/desktop/.cache/linux-obs-runtime

# Verify the tarball's layout, dependencies, run paths, and live agent.
node packages/desktop/scripts/smoke-test-linux-recorder.mjs
```

The prefix has the layout `platform_modules()` in
`recorder/src/agent/obs/platform/linux.rs` searches: `lib/libobs.so.0`,
`lib/obs-plugins`, `share/obs`, and the `obs-ffmpeg-mux` and `obs-nvenc-test`
helpers. `stage-linux-recorder.mjs` lays the agent and runtime out under
`resources/` like `nix/desktop.nix` does, copies the helpers beside the agent,
and rewrites their run paths for that layout.

`build-obs-runtime.sh` builds FFmpeg itself instead of using Ubuntu's
`libavcodec`. Ubuntu's build links most of its optional codec set, including
librsvg, GLib, and GnuTLS; bundling that closure would either pull a second
GLib into the recorder process (the agent opens GLib by name for the portal)
or leave the runtime depending on desktop libraries it cannot assume. The
minimal build keeps AAC and VAAPI encoding, MP4 muxing, and native
H.264/HEVC/AV1 decoding.

The frontend API is not a snag on OBS 32: `frontend/CMakeLists.txt` adds
`frontend/api` before checking `ENABLE_FRONTEND`, and that library links only
libobs. The build leaves the Qt UI off but installs
`libobs-frontend-api.so.0`, which is what obs-vkcapture's upstream link line
expects.

`exclusions.txt` is data, not prose: the build's dependency walker reads it to
decide what stays on the host, and the smoke test reads the same file to
reject both missing non-excluded dependencies and bundled system libraries.
