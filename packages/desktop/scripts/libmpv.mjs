import { spawnSync } from "node:child_process"
import { cp, mkdir, readFile, rm, writeFile } from "node:fs/promises"
import { join } from "node:path"

import { download, expand7z, fileSha256 } from "./archive.mjs"
import { cacheDir, resourcesDir } from "./obs-runtime.mjs"

// libmpv for the app's video player on Windows: shinchiro's mpv-dev build,
// mirrored on SourceForge, which keeps old builds where GitHub keeps only the
// last month. alloy-app links its import library (app/build.rs), and the
// install ships the DLL beside alloy.exe.

const build = "20261108-git-55d3feb45c"
const archiveName = `mpv-dev-x86_64-${build}.7z`
// Matches the digest GitHub publishes for the same file in
// shinchiro/mpv-winbuild-cmake's release 20261108.
const checksum =
  "7c147cb7ceaba717414e782ef4398de728f679db6e86daaa8aeb175670cb7994"
const dll = "libmpv-2.dll"

export const mpvResourcesDir = join(resourcesDir, "mpv")

/** Stages `libmpv-2.dll` and its MSVC import library, `mpv.lib`. */
export async function stageLibmpv() {
  const marker = join(mpvResourcesDir, ".build-checksum")
  if ((await readFile(marker, "utf8").catch(() => "")) === checksum) {
    console.log(`Using staged libmpv ${build}.`)
    return
  }

  const workDir = join(cacheDir, "mpv", build)
  const archive = join(workDir, archiveName)
  await mkdir(workDir, { recursive: true })
  if ((await fileSha256(archive)) !== checksum) {
    await download(
      `https://downloads.sourceforge.net/project/mpv-player-windows/libmpv/${archiveName}`,
      archive,
      { signal: AbortSignal.timeout(300_000) },
    )
    if ((await fileSha256(archive)) !== checksum) {
      await rm(archive, { force: true })
      throw new Error("libmpv archive checksum does not match.")
    }
  }

  const unpacked = join(workDir, "unpacked")
  await rm(unpacked, { recursive: true, force: true })
  expand7z(archive, unpacked)
  await rm(mpvResourcesDir, { recursive: true, force: true })
  await mkdir(mpvResourcesDir, { recursive: true })
  await cp(join(unpacked, dll), join(mpvResourcesDir, dll))

  // The archive's import library is MinGW's, so MSVC gets one made from the
  // DLL's exports.
  const definition = join(mpvResourcesDir, "mpv.def")
  const exports = dllExports(await readFile(join(mpvResourcesDir, dll)))
  await writeFile(
    definition,
    `LIBRARY ${dll}\nEXPORTS\n${exports.map((name) => `  ${name}\n`).join("")}`,
  )
  const lib = spawnSync(
    libExe(),
    [
      "/nologo",
      "/machine:x64",
      `/def:${definition}`,
      `/out:${join(mpvResourcesDir, "mpv.lib")}`,
    ],
    { stdio: "inherit" },
  )
  if (lib.error) throw lib.error
  if (lib.status !== 0) throw new Error("lib.exe could not write mpv.lib.")
  await writeFile(marker, checksum)
  console.log(`Staged libmpv ${build}.`)
}

/** The names a PE image exports, read from its export directory. */
export function dllExports(image) {
  const header = image.readUInt32LE(0x3c)
  if (image.readUInt32LE(header) !== 0x4550) throw new Error("Not a PE image.")
  const coff = header + 4
  const sectionCount = image.readUInt16LE(coff + 2)
  const optional = coff + 20
  const sections = optional + image.readUInt16LE(coff + 16)
  // The data directories follow 96 bytes of PE32 fields, or 112 of PE32+.
  const pe32Plus = image.readUInt16LE(optional) === 0x20b
  const exportRva = image.readUInt32LE(optional + (pe32Plus ? 112 : 96))
  const offset = (rva) => {
    for (let index = 0; index < sectionCount; index++) {
      const section = sections + index * 40
      const start = image.readUInt32LE(section + 12)
      const size = Math.max(
        image.readUInt32LE(section + 8),
        image.readUInt32LE(section + 16),
      )
      if (rva >= start && rva < start + size) {
        return rva - start + image.readUInt32LE(section + 20)
      }
    }
    throw new Error(`No section holds RVA ${rva}.`)
  }
  const directory = offset(exportRva)
  const names = offset(image.readUInt32LE(directory + 32))
  return Array.from(
    { length: image.readUInt32LE(directory + 24) },
    (_, index) => {
      const start = offset(image.readUInt32LE(names + index * 4))
      return image.toString("latin1", start, image.indexOf(0, start))
    },
  )
}

/** MSVC's lib.exe, which a developer prompt has on PATH and vswhere finds. */
function libExe() {
  const vswhere = join(
    process.env["ProgramFiles(x86)"] ?? "C:\\Program Files (x86)",
    "Microsoft Visual Studio",
    "Installer",
    "vswhere.exe",
  )
  const found = spawnSync(
    vswhere,
    [
      "-latest",
      "-products",
      "*",
      "-requires",
      "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
      "-find",
      "VC\\Tools\\MSVC\\**\\bin\\Hostx64\\x64\\lib.exe",
    ],
    { encoding: "utf8" },
  )
  return found.stdout?.split(/\r?\n/).find(Boolean) ?? "lib.exe"
}
