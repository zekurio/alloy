import { spawnSync } from "node:child_process"
import { createHash } from "node:crypto"
import { createReadStream } from "node:fs"
import { mkdir, readFile, rm, stat, writeFile } from "node:fs/promises"
import { join } from "node:path"

import { download, expandArchive, fileSha256 } from "./archive.mjs"
import { appDir, cacheDir, releaseDir, workspaceDir } from "./obs-runtime.mjs"

// Packs the app build-app.mjs staged into the NSIS installer, and writes
// alloy-update.yml, the release feed app/src/updater reads. The release adds
// the installer's signature to it (scripts/prepare-desktop-release.mjs).

// Windows runners have no NSIS, so Windows builds fetch this portable release.
// SourceForge's published MD5 matched the file when it was pinned.
const nsisVersion = "3.12"
const nsisChecksum =
  "56581f90db321581c5381193d796fffcf2d24b2f8fed2160a6c6a3baa67f2c4f"

const version = (
  await readFile(join(workspaceDir, "Cargo.toml"), "utf8")
).match(/^\[workspace\.package\]\nversion = "([^"]+)"/m)?.[1]
if (!version) throw new Error("Cargo.toml names no workspace version.")
const installer = `Alloy-Desktop-${version}-win-x64-setup.exe`
const installerPath = join(releaseDir, installer)

const makensis = spawnSync(
  await nsisCompiler(),
  [
    "-V2",
    "-WX",
    "-INPUTCHARSET",
    "UTF8",
    `-DVERSION=${version}`,
    `-DAPP_DIR=${appDir}`,
    `-DOUTFILE=${installerPath}`,
    join(import.meta.dirname, "..", "nsis", "installer.nsi"),
  ],
  { stdio: "inherit" },
)
if (makensis.error) throw makensis.error
if (makensis.status !== 0) process.exit(makensis.status ?? 1)

// The updater reads `version` and `path`; the digest and size describe the
// file for anyone checking it by hand.
const digest = createHash("sha512")
for await (const chunk of createReadStream(installerPath)) digest.update(chunk)
const { size } = await stat(installerPath)
await writeFile(
  join(releaseDir, "alloy-update.yml"),
  [
    `version: ${version}`,
    `path: ${installer}`,
    `sha512: ${digest.digest("base64")}`,
    `size: ${size}`,
    "",
  ].join("\n"),
)
console.log(`Built ${installer}.`)

/** The pinned NSIS on Windows; elsewhere, as for checking the script on
 * Linux, the makensis on PATH. */
async function nsisCompiler() {
  if (process.platform !== "win32") return "makensis"
  const dir = join(cacheDir, "nsis", nsisVersion)
  const compiler = join(dir, `nsis-${nsisVersion}`, "makensis.exe")
  const marker = join(dir, ".build-checksum")
  if ((await readFile(marker, "utf8").catch(() => "")) === nsisChecksum) {
    return compiler
  }
  const archive = join(dir, `nsis-${nsisVersion}.zip`)
  await rm(dir, { recursive: true, force: true })
  await mkdir(dir, { recursive: true })
  await download(
    `https://downloads.sourceforge.net/project/nsis/NSIS%203/${nsisVersion}/nsis-${nsisVersion}.zip`,
    archive,
    { signal: AbortSignal.timeout(300_000) },
  )
  if ((await fileSha256(archive)) !== nsisChecksum) {
    throw new Error("NSIS archive checksum does not match.")
  }
  expandArchive(archive, dir)
  await writeFile(marker, nsisChecksum)
  return compiler
}
