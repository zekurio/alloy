import { spawnSync } from "node:child_process"
import { createHash } from "node:crypto"
import { createReadStream, createWriteStream, mkdirSync } from "node:fs"
import { get } from "node:https"
import { join } from "node:path"
import { pipeline } from "node:stream/promises"

// Download, verify, and unpack the pinned OBS, FFmpeg, libmpv, and NSIS
// archives. Downloads stream to disk and hash in chunks, so a large archive
// never sits in memory.

const ATTEMPTS = 3

/**
 * Streams `url` to `destination`, following HTTPS redirects and retrying
 * network errors and server errors. `init.headers` go with every request and
 * `init.signal` aborts it. This uses node:https, not fetch: fetch's parser
 * fails an assertion when a mirror closes the connection while the download
 * waits on the disk, which SourceForge's mirrors do.
 */
export async function download(url, destination, init = {}) {
  for (let attempt = 1; ; attempt++) {
    try {
      return await downloadOnce(url, destination, init)
    } catch (cause) {
      if (attempt === ATTEMPTS || init.signal?.aborted || cause.permanent) {
        throw cause
      }
      process.stderr.write(`${cause.message} Retrying...\n`)
    }
  }
}

async function downloadOnce(url, destination, { headers = {}, signal } = {}) {
  let location = new URL(url)
  for (let redirects = 0; redirects <= 10; redirects++) {
    if (location.protocol !== "https:") {
      throw Object.assign(new Error(`Download of ${url} left HTTPS.`), {
        permanent: true,
      })
    }
    const response = await new Promise((resolve, reject) => {
      get(location, { headers, signal }, resolve).on("error", reject)
    })
    const status = response.statusCode ?? 0
    if (status >= 300 && status < 400 && response.headers.location) {
      response.resume()
      location = new URL(response.headers.location, location)
      continue
    }
    if (status !== 200) {
      response.resume()
      throw Object.assign(
        new Error(`Download of ${url} failed: HTTP ${status}.`),
        { permanent: status < 500 },
      )
    }
    await pipeline(response, createWriteStream(destination))
    return
  }
  throw new Error(`Download of ${url} redirected too often.`)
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
