import { spawnSync } from "node:child_process"
import { existsSync, mkdirSync, rmSync, symlinkSync } from "node:fs"
import { delimiter, join, resolve } from "node:path"

import {
  copyFileIfChanged,
  ensureResourceDir,
  normalizeObsRuntimeDir,
  obsResourcesDir,
  pruneObsRuntime,
  workspaceDir,
  agentResourcesDir,
  stageObsHelpers,
  stageObsRuntime,
} from "./obs-runtime.mjs"

const manifestPath = join(workspaceDir, "Cargo.toml")
const requireObsRuntime =
  process.argv.includes("--require-obs-runtime") ||
  process.env.ALLOY_REQUIRE_OBS_RUNTIME === "1"
const release = process.argv.includes("--release")
// build-app.mjs builds the agent with the app in one cargo run, then stages it.
const build = !process.argv.includes("--no-build")
const targetTriple = process.env.CARGO_BUILD_TARGET
// Both platforms record with OBS. Windows bundles its OBS runtime beside the
// agent; Linux uses the OBS in ALLOY_OBS_RUNTIME_DIR or the system's.
const windows = targetTriple
  ? targetTriple.includes("windows")
  : process.platform === "win32"
const linux = targetTriple
  ? targetTriple.includes("linux")
  : process.platform === "linux"
const binaryName = windows ? "alloy-agent.exe" : "alloy-agent"

if (!windows && !linux) {
  console.warn(
    "Skipping alloy-agent build: the native agent supports Windows and Linux.",
  )
  ensureResourceDir(agentResourcesDir)
  ensureResourceDir(obsResourcesDir)
  process.exit(0)
}

const obsRuntimeSource = windows ? resolveObsRuntimeSource() : null

const cargoArgs = [
  "build",
  "--manifest-path",
  manifestPath,
  "--package",
  "alloy-recorder",
  "--bin",
  "alloy-agent",
]
if (release) cargoArgs.push("--release")
if (targetTriple) cargoArgs.push("--target", targetTriple)

if (build) {
  const cargo = spawnSync("cargo", cargoArgs, { stdio: "inherit" })
  if (cargo.error) {
    console.error(`Failed to run cargo: ${cargo.error.message}`)
    process.exit(1)
  }
  if (cargo.status !== 0) process.exit(cargo.status ?? 1)
}

// The recorder is a member of the root Cargo workspace, so its artifacts land
// in the workspace target directory unless CARGO_TARGET_DIR overrides it.
const targetRoot = resolve(
  process.env.CARGO_TARGET_DIR ?? join(workspaceDir, "target"),
)
const profileDir = release ? "release" : "debug"
const buildDir = targetTriple
  ? join(targetRoot, targetTriple, profileDir)
  : join(targetRoot, profileDir)
const builtBinary = join(buildDir, binaryName)
if (!existsSync(builtBinary)) {
  console.error(`Sidecar build finished, but ${builtBinary} was not found.`)
  process.exit(1)
}

ensureResourceDir(agentResourcesDir)
copyFileIfChanged(builtBinary, join(agentResourcesDir, binaryName))

if (windows) {
  stageObsRuntime(obsRuntimeSource)
  stageObsHelpers()
  pruneObsRuntime()
} else {
  ensureResourceDir(obsResourcesDir)
  linkObsHelpers()
}

/** OBS starts its helpers from the running executable's folder, so the Linux
 * agent needs them beside it: the muxer, and the probe that tells whether
 * NVENC works. Links each from ALLOY_OBS_RUNTIME_DIR, else the first on PATH.
 * (Windows copies them from the OBS runtime with stageObsHelpers.) */
function linkObsHelpers() {
  const directories = [
    ...(process.env.ALLOY_OBS_RUNTIME_DIR
      ? [join(process.env.ALLOY_OBS_RUNTIME_DIR, "bin")]
      : []),
    ...(process.env.PATH ?? "").split(delimiter).filter(Boolean),
  ]
  const helpers = {
    "obs-ffmpeg-mux": "save replays",
    "obs-nvenc-test": "encode with NVENC",
  }
  for (const [helper, purpose] of Object.entries(helpers)) {
    const source = directories
      .map((directory) => join(directory, helper))
      .find((candidate) => existsSync(candidate))
    const destination = join(agentResourcesDir, helper)
    rmSync(destination, { force: true })
    if (source) {
      symlinkSync(source, destination)
    } else {
      console.warn(
        `${helper} was not found; set ALLOY_OBS_RUNTIME_DIR so the agent can ${purpose}.`,
      )
    }
  }
}

function resolveObsRuntimeSource() {
  const runtimeDir = process.env.ALLOY_OBS_RUNTIME_DIR
  mkdirSync(obsResourcesDir, { recursive: true })

  if (!runtimeDir) {
    if (requireObsRuntime) {
      const stagedRuntime = normalizeObsRuntimeDir(obsResourcesDir)
      if (stagedRuntime) return stagedRuntime

      console.error(
        [
          "A valid OBS runtime is required for this build.",
          `Set ALLOY_OBS_RUNTIME_DIR to an OBS runtime root containing obs.dll, or pre-stage one in ${obsResourcesDir}.`,
        ].join("\n"),
      )
      process.exit(1)
    }

    return null
  }

  if (!existsSync(runtimeDir)) {
    return failOrWarn(`ALLOY_OBS_RUNTIME_DIR does not exist: ${runtimeDir}`)
  }

  const runtimeRoot = normalizeObsRuntimeDir(runtimeDir)
  if (!runtimeRoot) {
    return failOrWarn(
      `ALLOY_OBS_RUNTIME_DIR does not contain obs.dll in a supported OBS runtime layout: ${runtimeDir}`,
    )
  }

  return runtimeRoot
}

function failOrWarn(message) {
  if (requireObsRuntime) {
    console.error(message)
    process.exit(1)
  }

  console.warn(message)
  return null
}
