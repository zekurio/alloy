import { spawnSync } from "node:child_process"
import { cpSync, mkdirSync, rmSync } from "node:fs"
import { join, resolve } from "node:path"

import { mpvResourcesDir, stageLibmpv } from "./libmpv.mjs"
import { appDir, resourcesDir, workspaceDir } from "./obs-runtime.mjs"

// Builds the release app and lays it out as installed: `alloy(.exe)`, with
// libmpv beside it on Windows, and the `resources/` folder app/src/paths.rs
// looks for next to it. nsis/installer.nsi packs this folder, and its
// uninstaller removes this layout.
//
// `--timings` passes through to cargo, which writes its timings report to
// target/cargo-timings; scripts/cargo-timings.mjs digests it.

const windows = process.platform === "win32"

// The app links libmpv (app/build.rs), so it is staged before the build.
if (windows) await stageLibmpv()
// One cargo run builds the app and the agent, so the two release binaries
// compile and link side by side.
run("cargo", [
  "build",
  "--manifest-path",
  join(workspaceDir, "Cargo.toml"),
  "--locked",
  "--release",
  "--package",
  "alloy-recorder",
  "--bin",
  "alloy-agent",
  "--package",
  "alloy-app",
  "--bin",
  "alloy",
  ...(process.argv.includes("--timings") ? ["--timings"] : []),
])
run(process.execPath, [
  join(import.meta.dirname, "prepare-native.mjs"),
  "--release",
  "--no-build",
])

const built = resolve(
  process.env.CARGO_TARGET_DIR ?? join(workspaceDir, "target"),
  "release",
)
const executable = windows ? "alloy.exe" : "alloy"
rmSync(appDir, { recursive: true, force: true })
mkdirSync(appDir, { recursive: true })
cpSync(join(built, executable), join(appDir, executable))
if (windows) {
  cpSync(join(mpvResourcesDir, "libmpv-2.dll"), join(appDir, "libmpv-2.dll"))
}
for (const name of ["agent", "obs-runtime", "ffmpeg"]) {
  cpSync(join(resourcesDir, name), join(appDir, "resources", name), {
    recursive: true,
    // The Linux agent links OBS's muxer helper from the system.
    dereference: true,
    filter: (source) => !/(\.gitkeep|\.build-checksum|\.pdb)$/i.test(source),
  })
}
console.log(`Staged the app in ${appDir}.`)

function run(command, args) {
  const result = spawnSync(command, args, { stdio: "inherit" })
  if (result.error) throw result.error
  if (result.status !== 0) process.exit(result.status ?? 1)
}
