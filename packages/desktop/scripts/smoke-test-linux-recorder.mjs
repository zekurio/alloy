import { spawn, spawnSync } from "node:child_process"
import {
  closeSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readFileSync,
  readSync,
  readdirSync,
  rmSync,
  chmodSync,
} from "node:fs"
import { tmpdir } from "node:os"
import { basename, join, resolve } from "node:path"
import { createInterface } from "node:readline"

import { releaseDir } from "./obs-runtime.mjs"

// Checks a staged Linux recorder without trusting the build:
//
//   node smoke-test-linux-recorder.mjs [--stage <root>]
//
// It verifies the runtime layout the agent searches, every module in
// platform_modules, the two helpers beside the agent, the pins manifest, each
// ELF file's dependencies and run paths, and finally starts the agent under
// Xvfb and asks it to load libobs and enumerate its encoders.
//
// A dependency that is neither bundled nor on exclusions.txt fails the check:
// the point is to catch a runtime that only works on the build machine.

const scriptDir = import.meta.dirname
const linuxDir = join(scriptDir, "linux")
const explicitRuntime = optionValue("--runtime")
const explicitAgent = optionValue("--agent")
if (Boolean(explicitRuntime) !== Boolean(explicitAgent)) {
  fail("pass both --runtime and --agent, or neither")
}
const stage = explicitRuntime ? null : findStage()
const runtime = resolve(
  explicitRuntime ?? join(stage, "resources", "obs-runtime"),
)
const agentDir = resolve(explicitAgent ?? join(stage, "resources", "agent"))
const pinsFile = resolve(optionValue("--pins") ?? join(linuxDir, "pins.conf"))
const modulesFile = resolve(
  optionValue("--modules") ?? join(linuxDir, "runtime-modules.txt"),
)
const exclusionsFile = resolve(
  optionValue("--exclusions") ?? join(linuxDir, "exclusions.txt"),
)

const modules = readList(modulesFile)
const exclusions = readList(exclusionsFile).map(globToRegExp)
const pins = parseKeyValue(readFileSync(pinsFile, "utf8"), pinsFile)

checkLayout()
checkManifest()
checkBundledExclusions()
checkElfFiles()
await checkLiveAgent()

console.log("Linux recorder smoke test passed.")

/** Reads the single staged recorder folder unless --stage names one. */
function findStage() {
  const explicit = optionValue("--stage")
  if (explicit) return resolve(explicit)

  const parent = join(releaseDir, "linux-recorder")
  if (!existsSync(parent)) {
    fail(
      `No staged recorder was found. Run stage-linux-recorder.mjs first, or pass --stage.`,
    )
  }
  const candidates = readdirSync(parent, { withFileTypes: true })
    .filter(
      (entry) =>
        entry.isDirectory() &&
        /^alloy-recorder-.*-linux-x86_64$/.test(entry.name),
    )
    .map((entry) => join(parent, entry.name))
  if (candidates.length !== 1) {
    fail(
      `Expected one staged recorder in ${parent}, found ${candidates.length}. Pass --stage.`,
    )
  }
  return candidates[0]
}

function checkLayout() {
  const required = [
    join(runtime, "lib", "libobs.so.0"),
    join(runtime, "share", "obs", "libobs"),
    join(agentDir, "alloy-agent"),
    join(agentDir, "obs-ffmpeg-mux"),
    join(agentDir, "obs-nvenc-test"),
    join(runtime, "bin", "obs-ffmpeg-mux"),
    join(runtime, "bin", "obs-nvenc-test"),
  ]
  for (const path of required) {
    if (!existsSync(path)) fail(`missing ${path}`)
  }
  if (!listFiles(join(runtime, "lib")).some(isOpenGlModule)) {
    fail(`missing libobs-opengl.so* in ${join(runtime, "lib")}`)
  }
  if (!listFiles(join(runtime, "lib")).some(isFrontendApi)) {
    fail(`missing libobs-frontend-api.so* in ${join(runtime, "lib")}`)
  }
  for (const module of modules) {
    const path = join(runtime, "lib", "obs-plugins", `${module}.so`)
    if (!existsSync(path)) fail(`missing OBS module ${module} at ${path}`)
  }
  console.log(
    `Layout: libobs, libobs-opengl, ${modules.length} modules, 2 helpers.`,
  )
}

function checkManifest() {
  const manifestPath = join(runtime, "share", "obs", "alloy-runtime-pins.txt")
  if (!existsSync(manifestPath))
    fail(`missing pins manifest at ${manifestPath}`)
  const manifest = parseKeyValue(
    readFileSync(manifestPath, "utf8"),
    manifestPath,
  )
  const pairs = [
    ["obs_tag", "OBS_TAG"],
    ["obs_commit", "OBS_COMMIT"],
    ["obs_vkcapture_tag", "OBS_VKCAPTURE_TAG"],
    ["obs_vkcapture_commit", "OBS_VKCAPTURE_COMMIT"],
    ["obs_pipewire_audio_tag", "OBS_PIPEWIRE_AUDIO_TAG"],
    ["obs_pipewire_audio_commit", "OBS_PIPEWIRE_AUDIO_COMMIT"],
    ["ffmpeg_tag", "FFMPEG_TAG"],
    ["ffmpeg_commit", "FFMPEG_COMMIT"],
  ]
  for (const [manifestKey, pinKey] of pairs) {
    if (manifest[manifestKey] !== pins[pinKey]) {
      fail(
        `runtime pin ${manifestKey}=${manifest[manifestKey] ?? "(missing)"} does not match ${pinKey}=${pins[pinKey] ?? "(missing)"}`,
      )
    }
  }
  console.log(
    "Manifest: OBS, obs-vkcapture, obs-pipewire-audio, and FFmpeg pins match.",
  )
}

function checkBundledExclusions() {
  const files = [...listFiles(runtime), ...listFiles(agentDir)]
  for (const file of files) {
    const name = basename(file)
    if (isExcluded(name)) {
      fail(`${file} is on exclusions.txt and must not be bundled`)
    }
  }
}

function checkElfFiles() {
  const files = [...listFiles(runtime), ...listFiles(agentDir)].filter(isElf)

  const problems = []
  for (const file of files) {
    const relative = stage ? file.replace(`${stage}/`, "") : file

    const ldd = spawnSync("ldd", [file], { encoding: "utf8" })
    if (ldd.error) fail(`could not run ldd: ${ldd.error.message}`)
    for (const line of ldd.stdout.split("\n")) {
      const missing = line.match(/^\s*(\S+)\s+=>\s+not found\s*$/)
      if (missing && !isExcluded(basename(missing[1]))) {
        problems.push(
          `${relative}: ${missing[1]} is not found and is not excluded`,
        )
        continue
      }

      const resolved = line.match(/^\s*(\S+)\s+=>\s+(\/\S+)\s+\(0x[0-9a-f]+\)$/)
      if (!resolved) continue
      const name = basename(resolved[1])
      if (isExcluded(name)) continue
      if (!isInside(resolved[2], runtime) && !isInside(resolved[2], agentDir)) {
        problems.push(
          `${relative}: ${name} resolves to ${resolved[2]} outside the runtime; bundle it or add it to exclusions.txt`,
        )
      }
    }

    const readelf = spawnSync("readelf", ["-d", file], { encoding: "utf8" })
    if (readelf.status !== 0) continue
    for (const line of readelf.stdout.split("\n")) {
      const runPath = line.match(
        /\((?:RUNPATH|RPATH)\)\s+Library (?:runpath|rpath): \[(.*)\]/,
      )
      if (!runPath) continue
      for (const entry of runPath[1].split(":")) {
        if (entry && !entry.startsWith("$ORIGIN")) {
          problems.push(`${relative}: absolute run path entry ${entry}`)
        }
      }
    }
  }

  if (problems.length > 0) {
    fail(`ELF check failed:\n  ${problems.join("\n  ")}`)
  }
  console.log(
    `ELF: ${files.length} files have resolvable dependencies and relative run paths.`,
  )
}

async function checkLiveAgent() {
  const temp = mkdtempSync(join(tmpdir(), "alloy-recorder-smoke-"))
  const agent = join(agentDir, "alloy-agent")
  const env = {
    ...process.env,
    ALLOY_OBS_RUNTIME_DIR: runtime,
    GALLIUM_DRIVER: "llvmpipe",
    HOME: join(temp, "home"),
    LIBGL_ALWAYS_SOFTWARE: "1",
    MESA_LOADER_DRIVER_OVERRIDE: "llvmpipe",
    RUST_BACKTRACE: "1",
    XDG_CACHE_HOME: join(temp, "cache"),
    XDG_CONFIG_HOME: join(temp, "config"),
    XDG_RUNTIME_DIR: join(temp, "run"),
  }
  for (const folder of [
    env.HOME,
    env.XDG_CACHE_HOME,
    env.XDG_CONFIG_HOME,
    env.XDG_RUNTIME_DIR,
  ]) {
    mkdirSync(folder, { recursive: true })
  }
  chmodSync(env.XDG_RUNTIME_DIR, 0o700)

  // libobs opens the graphics module and needs an X display even for the
  // encoder probe. The workflow installs Xvfb and Mesa's llvmpipe. When the
  // test starts its own X server, keep a Wayland session in the parent
  // environment from taking precedence in the agent.
  if (!process.env.DISPLAY) {
    env.WAYLAND_DISPLAY = ""
    env.XDG_SESSION_TYPE = "x11"
  }
  const command = process.env.DISPLAY ? agent : "xvfb-run"
  const args = process.env.DISPLAY
    ? []
    : ["-a", "-s", "-screen 0 1920x1080x24", agent]
  const child = spawn(command, args, {
    cwd: temp,
    detached: true,
    env,
    stdio: ["pipe", "pipe", "pipe"],
  })

  let stderr = ""
  const pending = new Map()
  let nextId = 1
  let terminalError = null

  // A closed pipe is reported by the close handler below; ignoring the
  // stdin error keeps an early exit from crashing the test.
  child.stdin.on("error", () => {})
  child.stderr.setEncoding("utf8")
  child.stderr.on("data", (chunk) => {
    stderr += chunk
  })
  child.on("error", (error) => {
    terminalError =
      error.code === "ENOENT"
        ? new Error(
            `${command} is required for the live agent check; install xvfb.`,
          )
        : error
    rejectAll(terminalError)
  })
  child.on("close", (code, signal) => {
    if (!terminalError) {
      terminalError = new Error(
        `the agent exited before answering (code ${code}, signal ${signal})`,
      )
    }
    rejectAll(terminalError)
  })

  createInterface({ input: child.stdout }).on("line", (line) => {
    let message
    try {
      message = JSON.parse(line)
    } catch {
      return
    }
    if (message.event) return
    const waiter = pending.get(message.id)
    if (!waiter) return
    pending.delete(message.id)
    clearTimeout(waiter.timer)
    waiter.resolve(message)
  })

  function request(method, params, timeoutMs) {
    if (terminalError) return Promise.reject(terminalError)
    const id = nextId++
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        pending.delete(id)
        reject(new Error(`${method} timed out after ${timeoutMs}ms`))
      }, timeoutMs)
      pending.set(id, { resolve, reject, timer })
      child.stdin.write(
        `${JSON.stringify({ id, method, params, deadlineUnixMs: null })}\n`,
      )
    })
  }

  function rejectAll(error) {
    for (const waiter of pending.values()) {
      clearTimeout(waiter.timer)
      waiter.reject(error)
    }
    pending.clear()
  }

  let failure = null
  try {
    const version = await request("version", {}, 30_000)
    if (!version.ok) throw new Error(`version failed: ${version.error}`)
    if (version.result?.name !== "alloy-agent") {
      throw new Error(
        `the live process is not alloy-agent: ${JSON.stringify(version.result)}`,
      )
    }
    if (version.result?.protocolVersion !== 1) {
      throw new Error(
        `unexpected protocol version: ${version.result?.protocolVersion}`,
      )
    }

    const base = settings(temp)
    const probe = await request(
      "configure",
      configureParams(temp, runtime, base, false),
      180_000,
    )
    if (!probe.ok) {
      throw new Error(`the encoder probe failed: ${probe.error}`)
    }
    if (!probe.result?.availableCodecs?.includes("h264")) {
      throw new Error(
        `libobs did not list the software H.264 encoder: ${JSON.stringify(probe.result)}`,
      )
    }

    const started = await request(
      "configure",
      configureParams(temp, runtime, base, true),
      180_000,
    )
    if (!started.ok) {
      throw new Error(`starting libobs failed: ${started.error}`)
    }
    if (started.result?.backend !== "ready") {
      throw new Error(
        `libobs did not start: backend=${started.result?.backend} message=${started.result?.message}`,
      )
    }
    if (!started.result?.availableCodecs?.includes("h264")) {
      throw new Error(
        `running libobs did not list the software H.264 encoder: ${JSON.stringify(started.result)}`,
      )
    }

    const shutdown = await request("shutdown", {}, 30_000)
    if (!shutdown.ok) throw new Error(`shutdown failed: ${shutdown.error}`)

    console.log(
      "Live agent: libobs started with the capture module set; software H.264 encoder listed.",
    )
  } catch (error) {
    failure = error
  } finally {
    child.stdin.end()
    await stop(child)
    rmSync(temp, { recursive: true, force: true })
  }

  if (failure) {
    fail(`${failure.message}\n${tail(stderr)}`)
  }
}

function settings(temp) {
  return {
    enabled: false,
    captureMode: "game",
    selectedDisplayId: "",
    allowedGames: [],
    deniedGames: [],
    audioMode: "devices",
    audioDevices: [],
    audioApplications: [],
    encoder: "software",
    gpu: "auto",
    codec: "h264",
    qualityProfile: "custom",
    resolution: "1080p",
    fps: 60,
    bitrate: "auto",
    customQuality: { resolution: "1080p", fps: 60, bitrate: "auto" },
    replayBufferSeconds: 90,
    bufferStorage: "memory",
    outputFolder: join(temp, "output"),
    hotkeys: { screenshot: "F7", clip: "F8" },
  }
}

function configureParams(temp, runtimeDir, recordingSettings, enabled) {
  return {
    settings: { ...recordingSettings, enabled },
    agentStateFolder: join(temp, "state"),
    outputFolder: join(temp, "output"),
    replayScratchFolder: join(temp, "replay"),
    obsRuntimeDir: runtimeDir,
  }
}

async function stop(child) {
  if (child.exitCode !== null || child.signalCode !== null) return
  const closed = new Promise((resolve) => child.once("close", resolve))
  try {
    process.kill(-child.pid, "SIGTERM")
  } catch {
    child.kill("SIGTERM")
  }
  const timeout = new Promise((resolve) => setTimeout(resolve, 10_000))
  await Promise.race([closed, timeout])
  if (child.exitCode === null && child.signalCode === null) {
    try {
      process.kill(-child.pid, "SIGKILL")
    } catch {
      child.kill("SIGKILL")
    }
    await closed
  }
}

function listFiles(directory) {
  if (!existsSync(directory)) return []
  const files = []
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const path = join(directory, entry.name)
    if (entry.isDirectory()) files.push(...listFiles(path))
    else if (entry.isFile()) files.push(path)
  }
  return files.sort((left, right) => left.localeCompare(right))
}

function isOpenGlModule(path) {
  return basename(path).startsWith("libobs-opengl.so")
}

function isFrontendApi(path) {
  return basename(path).startsWith("libobs-frontend-api.so")
}

function isElf(path) {
  let fd
  try {
    fd = openSync(path, "r")
    const header = Buffer.alloc(4)
    readSync(fd, header, 0, 4, 0)
    return (
      header[0] === 0x7f &&
      header[1] === 0x45 &&
      header[2] === 0x4c &&
      header[3] === 0x46
    )
  } catch {
    return false
  } finally {
    if (fd !== undefined) closeSync(fd)
  }
}

function isInside(path, directory) {
  const root = resolve(directory)
  const candidate = resolve(path)
  return candidate === root || candidate.startsWith(`${root}/`)
}

function isExcluded(name) {
  return exclusions.some((pattern) => pattern.test(name))
}

function readList(path) {
  return readFileSync(path, "utf8")
    .split("\n")
    .map((line) => line.replace(/#.*/, "").trim())
    .filter(Boolean)
}

function parseKeyValue(text, path) {
  const values = {}
  for (const line of text.split("\n")) {
    const trimmed = line.trim()
    if (!trimmed || trimmed.startsWith("#")) continue
    const equals = trimmed.indexOf("=")
    if (equals === -1) fail(`${path}: expected KEY=value, got ${trimmed}`)
    values[trimmed.slice(0, equals)] = trimmed.slice(equals + 1)
  }
  return values
}

function globToRegExp(glob) {
  let source = "^"
  for (const character of glob) {
    if (character === "*") source += ".*"
    else if (character === "?") source += "."
    else source += character.replace(/[.+^${}()|[\]\\]/g, "\\$&")
  }
  return new RegExp(`${source}$`)
}

function tail(text, lines = 80) {
  const split = text.trimEnd().split("\n")
  return split.slice(-lines).join("\n")
}

function optionValue(name) {
  const exactIndex = process.argv.indexOf(name)
  if (exactIndex !== -1) return process.argv[exactIndex + 1] ?? null

  const prefixed = process.argv.find((arg) => arg.startsWith(`${name}=`))
  return prefixed?.slice(name.length + 1) ?? null
}

function fail(message) {
  console.error(`error: ${message}`)
  process.exit(1)
}
