# The OBS runtime the desktop recorder loads on Linux, as one prefix:
# libobs with the modules the recorder opens and the muxer helper,
# obs-vkcapture for game capture, obs-pipewire-audio-capture for device and
# application audio, and the libpipewire it links, which the recorder also
# loads for the audio inventory and level meters. The recorder finds it
# through `ALLOY_OBS_RUNTIME_DIR`.
#
# Like the Windows runtime, it holds only what the recorder loads. The files
# are copied out of nixpkgs' OBS, so they still come from the binary cache,
# but without the rest of OBS: its UI, browser source, scripting and VLC
# source bring in Qt, CEF, Python and VLC, over 2 GiB in all.
{
  lib,
  stdenvNoCC,
  obs-studio,
  obs-studio-plugins,
  pipewire,
  util-linux,
  libvpl,
  patchelf,
  removeReferencesTo,
}:

let
  # `platform_modules` in packages/desktop/recorder/src/agent/obs/platform/linux.rs.
  modules = [
    "obs-ffmpeg"
    "obs-x264"
    "obs-outputs"
    "obs-nvenc"
    "obs-qsv11"
    "linux-capture"
    "linux-pipewire"
  ];
  plugins = [
    obs-studio-plugins.obs-vkcapture
    obs-studio-plugins.obs-pipewire-audio-capture
  ];
  # What the runtime takes files from, and must not refer to: OBS; util-linux,
  # of which libobs links only libuuid; and libvpl, of which obs-qsv11 needs
  # only the library, not the examples and sample videos that are most of it.
  # PipeWire stays a reference: a desktop that records audio already has it.
  replaced = [
    obs-studio
    (lib.getLib util-linux)
    libvpl
  ];
in
stdenvNoCC.mkDerivation {
  pname = "alloy-obs-runtime";
  inherit (obs-studio) version;

  dontUnpack = true;
  dontBuild = true;
  # The libraries keep OBS's run paths, /run/opengl-driver/lib included,
  # which a shrink would drop since it doesn't exist in the sandbox.
  dontPatchELF = true;
  dontStrip = true;

  nativeBuildInputs = [
    patchelf
    removeReferencesTo
  ];

  installPhase = ''
    runHook preInstall

    mkdir -p $out/bin $out/lib/obs-plugins $out/share/obs/obs-plugins
    # obs-vkcapture links the frontend API, whose calls do nothing without
    # OBS's UI.
    cp -P ${obs-studio}/lib/libobs{,-opengl,-frontend-api}.so* $out/lib/
    cp -r ${obs-studio}/share/obs/libobs $out/share/obs/
    # Without the wrapper OBS's UI runs its helpers in, whose environment
    # names Qt and VLC.
    for helper in obs-ffmpeg-mux obs-nvenc-test; do
      cp ${obs-studio}/bin/.$helper-wrapped $out/bin/$helper
    done
    # OBS 33 moved modules from lib/obs-plugins and share/obs/obs-plugins to
    # lib/obs-modules/<group> and share/obs/obs-modules/<group>, where the
    # group is `core` for OBS's own and `plugins` for third-party ones, which
    # move over one by one. Take each module from whichever layout its package
    # uses, and keep the old layout here, which the recorder searches.
    shopt -s nullglob
    copyModule() {
      local package=$1 module=$2 bin data
      for bin in $package/lib/obs-plugins/$module.so $package/lib/obs-modules/*/$module.so; do
        [ -e $bin ] || continue
        cp $bin $out/lib/obs-plugins/
        for data in $package/share/obs/obs-plugins/$module $package/share/obs/obs-modules/*/$module; do
          [ -e $data ] || continue
          cp -r $data $out/share/obs/obs-plugins/
        done
        return
      done
      echo "OBS module $module not found in $package" >&2
      return 1
    }
    for module in ${lib.escapeShellArgs modules}; do
      copyModule ${obs-studio} $module
    done
    for plugin in ${lib.escapeShellArgs plugins}; do
      found=
      for bin in $plugin/lib/obs-plugins/*.so $plugin/lib/obs-modules/*/*.so; do
        module=$(basename $bin .so)
        copyModule $plugin $module
        found=1
      done
      if [ -z "$found" ]; then
        echo "no OBS module found in $plugin" >&2
        exit 1
      fi
    done
    shopt -u nullglob
    ln -s ${pipewire}/lib/libpipewire-0.3.so.0 $out/lib/
    cp -P ${lib.getLib util-linux}/lib/libuuid.so.1* ${libvpl}/lib/libvpl.so.2* $out/lib/
    chmod -R u+w $out

    # The files find libobs and the libraries above in their packages'
    # folders; point them at this one, and drop OBS's compiled-in paths,
    # which the recorder replaces with this prefix's.
    for file in $out/lib/*.so.* $out/lib/obs-plugins/*.so $out/bin/*; do
      [ -L "$file" ] && continue
      rpath=$(patchelf --print-rpath "$file")
      for package in ${lib.escapeShellArgs replaced}; do
        rpath=''${rpath//"$package/lib"/$out/lib}
      done
      patchelf --set-rpath "$rpath" "$file"
      remove-references-to ${lib.concatMapStringsSep " " (package: "-t ${package}") replaced} "$file"
    done

    runHook postInstall
  '';

  disallowedReferences = replaced;

  meta = {
    description = "OBS runtime for the Alloy desktop recorder";
    platforms = lib.platforms.linux;
  };
}
