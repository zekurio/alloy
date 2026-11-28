import { readFile, readdir, writeFile } from "node:fs/promises"
import { join } from "node:path"

// Finishes the desktop release assets in packages/desktop/release once the
// installer is signed with the update key (`<installer>.sig`):
// `alloy-update.yml`, which build-installer.mjs wrote, gains the signature the
// app checks before it installs an update.

const version = process.argv[2]
if (!version || !/^\d+\.\d+\.\d+$/.test(version)) {
  throw new Error("Pass the release version as X.Y.Z.")
}
const output = "packages/desktop/release"
const feed = "alloy-update.yml"
const installer = `Alloy-Desktop-${version}-win-x64-setup.exe`
const files = await readdir(output)
for (const name of [installer, `${installer}.sig`, feed]) {
  if (!files.includes(name)) throw new Error(`Missing ${name} in ${output}.`)
}

const signature = (
  await readFile(join(output, `${installer}.sig`), "utf8")
).trim()
if (!/^[A-Za-z0-9+/=]+$/.test(signature)) {
  throw new Error("The installer has no valid update signature.")
}

const feedPath = join(output, feed)
const updateInfo = await readFile(feedPath, "utf8")
if (!updateInfo.includes(`version: ${version}\n`)) {
  throw new Error(`${feed} does not describe version ${version}.`)
}
if (!updateInfo.includes(`path: ${installer}\n`)) {
  throw new Error(`${feed} does not point at ${installer}.`)
}
await writeFile(
  feedPath,
  `${updateInfo.replace(/^alloySignature: .*\n/m, "").trimEnd()}\nalloySignature: '${signature}'\n`,
)

console.log(`Prepared desktop release ${version}.`)
