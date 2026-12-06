import { spawnSync } from "node:child_process"
import {
  chmodSync,
  cpSync,
  existsSync,
  mkdirSync,
  readFileSync,
  realpathSync,
  rmSync,
  statSync,
} from "node:fs"
import { join, resolve } from "node:path"

import { releaseDir, workspaceDir } from "./obs-runtime.mjs"

// Stages the Linux recorder for a portable tarball:
//
//   alloy-recorder-<version>-linux-x86_64/
//     resources/agent/alloy-agent
//     resources/agent/obs-ffmpeg-mux
//     resources/agent/obs-nvenc-test
//     resources/obs-runtime/...
//
// The same shape nix/desktop.nix installs under resources/. The OBS runtime
// comes from build-obs-runtime.sh (or any prefix with lib/libobs.so.0); the
// agent comes from a release cargo build.
//
//   node stage-linux-recorder.mjs --obs-runtime <prefix> [--no-build] [--out <tarball>]
//
// The agent starts OBS's helpers from its own folder, so the two helpers are
// copied beside it and their run path is rewritten to point at
// ../obs-runtime/lib, where the staged runtime lives.

const helpers = ["obs-ffmpeg-mux", "obs-nvenc-test"]

const obsRuntime = resolve(
  optionValue("--obs-runtime") ??
    join(workspaceDir, "packages/desktop/resources/obs-runtime"),
)
const build = !process.argv.includes("--no-build")
const version = workspaceVersion()
const rootName = `alloy-recorder-${version}-linux-x86_64`
const stageParent = join(releaseDir, "linux-recorder")
const stageRoot = join(stageParent, rootName)
const resources = join(stageRoot, "resources")
const agentDir = join(resources, "agent")
const runtimeDir = join(resources, "obs-runtime")
const tarball = resolve(
  optionValue("--out") ?? join(releaseDir, `${rootName}.tar.zst`),
)

if (process.platform !== "linux") {
  console.error("The Linux recorder tarball can only be staged on Linux.")
  process.exit(1)
}

if (process.env.CARGO_BUILD_TARGET?.includes("windows")) {
  console.error("CARGO_BUILD_TARGET names Windows; this tarball is Linux only.")
  process.exit(1)
}

verifyRuntime(obsRuntime)

if (build) {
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
  ])
}

const targetRoot = resolve(
  process.env.CARGO_TARGET_DIR ?? join(workspaceDir, "target"),
)
const buildDir = process.env.CARGO_BUILD_TARGET
  ? join(targetRoot, process.env.CARGO_BUILD_TARGET, "release")
  : join(targetRoot, "release")
const builtAgent = join(buildDir, "alloy-agent")
if (!existsSync(builtAgent)) {
  console.error(`The agent build finished, but ${builtAgent} was not found.`)
  process.exit(1)
}

rmSync(stageParent, { recursive: true, force: true })
rmSync(tarball, { force: true })
mkdirSync(agentDir, { recursive: true })

cpSync(builtAgent, join(agentDir, "alloy-agent"))
chmodSync(join(agentDir, "alloy-agent"), 0o755)
// The agent opens libobs from the runtime path the host passes and finds
// every other library on the system. A build run path would only name the
// machine that produced it.
run("patchelf", ["--remove-rpath", join(agentDir, "alloy-agent")])
cpSync(realpathSync(obsRuntime), runtimeDir, { recursive: true })

for (const helper of helpers) {
  const staged = join(agentDir, helper)
  cpSync(join(obsRuntime, "bin", helper), staged)
  chmodSync(staged, 0o755)
  // The tarball's layout, not the build prefix's: the helper is beside the
  // agent, and the runtime is a sibling folder.
  run("patchelf", ["--set-rpath", "$ORIGIN:$ORIGIN/../obs-runtime/lib", staged])
}

run("tar", ["--zstd", "-cf", tarball, "-C", stageParent, rootName])

console.log(`Staged ${stageRoot}.`)
console.log(`Wrote ${tarball} (${formatMegabytes(statSync(tarball).size)}).`)

/** Fails early on a prefix that would produce a runtime the agent can't load. */
function verifyRuntime(prefix) {
  const required = [
    "lib/libobs.so.0",
    "lib/obs-plugins",
    "share/obs/libobs",
    "bin/obs-ffmpeg-mux",
    "bin/obs-nvenc-test",
  ]
  for (const path of required) {
    if (!existsSync(join(prefix, path))) {
      console.error(
        [
          `${prefix} is not an OBS runtime prefix: ${path} is missing.`,
          "Build one with packages/desktop/scripts/linux/build-obs-runtime.sh.",
        ].join("\n"),
      )
      process.exit(1)
    }
  }
}

function workspaceVersion() {
  const match = readFileSync(join(workspaceDir, "Cargo.toml"), "utf8").match(
    /^\[workspace\.package\]\nversion = "([^"]+)"/m,
  )
  if (!match) throw new Error("Cargo.toml names no workspace version.")
  return match[1]
}

function run(command, args) {
  const result = spawnSync(command, args, { stdio: "inherit" })
  if (result.error) {
    if (result.error.code === "ENOENT") {
      console.error(`${command} is required; run install-build-deps.sh.`)
      process.exit(1)
    }
    throw result.error
  }
  if (result.status !== 0) process.exit(result.status ?? 1)
}

function optionValue(name) {
  const exactIndex = process.argv.indexOf(name)
  if (exactIndex !== -1) return process.argv[exactIndex + 1] ?? null

  const prefixed = process.argv.find((arg) => arg.startsWith(`${name}=`))
  return prefixed?.slice(name.length + 1) ?? null
}

function formatMegabytes(bytes) {
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}
