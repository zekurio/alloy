import { spawnSync } from "node:child_process"
import { createHash } from "node:crypto"
import { createReadStream, createWriteStream, mkdirSync } from "node:fs"
import { join } from "node:path"
import { Readable } from "node:stream"
import { pipeline } from "node:stream/promises"

// Download, verify, and unpack the pinned OBS, FFmpeg, libmpv, and NSIS
// archives. Downloads stream to disk and hash in chunks, so a large archive
// never sits in memory.

/** Streams `url` to `destination`. `init` is passed to `fetch`. */
export async function download(url, destination, init = {}) {
  const response = await fetch(url, init)
  if (!response.ok || !response.body) {
    throw new Error(
      `Download of ${url} failed: HTTP ${response.status} ${response.statusText}`,
    )
  }
  await pipeline(
    Readable.fromWeb(response.body),
    createWriteStream(destination),
  )
}

/** The file's SHA-256 as lowercase hex, or null when it does not exist. */
export async function fileSha256(path) {
  const hash = createHash("sha256")
  try {
    for await (const chunk of createReadStream(path)) hash.update(chunk)
  } catch (cause) {
    if (cause.code === "ENOENT") return null
    throw cause
  }
  return hash.digest("hex")
}

/**
 * Unpacks a ZIP into `destination`, replacing existing files. Windows ships
 * bsdtar as System32's tar.exe, which reads ZIPs; Git's GNU tar, which can
 * come first on PATH, does not.
 */
export function expandArchive(archive, destination) {
  const tar =
    process.platform === "win32"
      ? join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe")
      : "tar"
  mkdirSync(destination, { recursive: true })
  check(
    spawnSync(tar, ["-xf", archive, "-C", destination], { stdio: "inherit" }),
    archive,
  )
}

/**
 * Unpacks a 7z into `destination` with 7-Zip. Without it, Windows 11's tar.exe
 * reads 7z too; older ones lack its LZMA codec.
 */
export function expand7z(archive, destination) {
  const programFiles = process.env.ProgramFiles ?? "C:\\Program Files"
  for (const sevenZip of ["7z", join(programFiles, "7-Zip", "7z.exe")]) {
    const result = spawnSync(
      sevenZip,
      ["x", "-y", `-o${destination}`, archive],
      { stdio: ["ignore", "ignore", "inherit"] },
    )
    if (result.error?.code === "ENOENT") continue
    check(result, archive)
    return
  }
  expandArchive(archive, destination)
}

function check(result, archive) {
  if (result.error) throw result.error
  if (result.status !== 0) throw new Error(`Could not extract ${archive}.`)
}
