// Writes the lucide icons the native app draws to assets/icons/*.svg, from the
// same lucide-react release the web app renders, so both draw identical
// glyphs. Run it after adding a name to ICONS or bumping lucide-react:
//
//   node packages/desktop/app/scripts/generate-icons.mjs
//
// The SVGs are committed; building the app never needs Node.
import {
  readFileSync,
  mkdirSync,
  writeFileSync,
  readdirSync,
  rmSync,
} from "node:fs"
import { createRequire } from "node:module"
import { dirname, join } from "node:path"
import { fileURLToPath, pathToFileURL } from "node:url"

const here = dirname(fileURLToPath(import.meta.url))
const out = join(here, "../assets/icons")
// lucide-react is a dependency of @alloy/ui, so resolve it from there.
const require = createRequire(join(here, "../../../ui/package.json"))
const lucideRoot = dirname(require.resolve("lucide-react/package.json"))
const esm = join(lucideRoot, "dist/esm")

// Component names as the web app imports them (with or without `Icon`).
const ICONS = `
AlertCircle AppWindow ArrowLeft ArrowRight AtSign Ban Calendar Check
ChevronDown ChevronLeft ChevronRight ChevronUp CircleAlert CircleCheck
CircleDashed Clapperboard Clock3 Cloud Copy Crop Crosshair Database Download
ExternalLink Eye EyeOff FileQuestion FileUp Film FlipHorizontal2 FlipVertical2
FolderOpen FolderX Gamepad2 Gamepad Gauge Globe Hash History House Image
ImageOff Info KeyRound KeySquare Languages Layers Library Link2 Link2Off Link
LoaderCircle Lock LogIn LogOut Maximize2 Maximize Megaphone Mic Minus Monitor
Moon MoreHorizontal MoreVertical OctagonX Paintbrush Palette Pause Pencil Play
Plus Radio Redo2 RefreshCcw RefreshCw RotateCcw RotateCw Save Scissors Search
SearchX Send Server Settings Share2 ShieldOff ShieldUser Shrink
SlidersHorizontal Smartphone Sparkles Square Sun Tag Trash2 TriangleAlert
Trophy Undo2 UploadCloud Upload UserCheck User UserKey UserPlus Users UserX
Video VideoOff Volume1 Volume2 VolumeX Webhook X Minimize2 Grid2x2 List
Folder Keyboard Bell Power Command CornerDownLeft Circle CircleX ArrowUpDown
`
  .split(/\s+/)
  .filter(Boolean)

// Map export names to icon module files through the package index.
const index = readFileSync(join(esm, "lucide-react.mjs"), "utf8")
const files = new Map()
for (const match of index.matchAll(
  /export \{([^}]+)\} from '\.\/icons\/([^']+)\.mjs'/g,
)) {
  for (const part of match[1].split(",")) {
    const name = part
      .trim()
      .split(/\s+as\s+/)
      .pop()
    files.set(name, match[2])
  }
}

function attrs(props) {
  return Object.entries(props)
    .filter(([key]) => key !== "key")
    .map(([key, value]) => `${key}="${String(value).replace(/"/g, "&quot;")}"`)
    .join(" ")
}

mkdirSync(out, { recursive: true })
for (const file of readdirSync(out)) {
  if (file.endsWith(".svg")) rmSync(join(out, file))
}
const written = new Set()
for (const name of ICONS) {
  const file = files.get(name) ?? files.get(`${name}Icon`)
  if (!file) throw new Error(`lucide-react has no icon named ${name}`)
  if (written.has(file)) continue
  written.add(file)
  const module = await import(
    pathToFileURL(join(esm, "icons", `${file}.mjs`)).href
  )
  const body = module.__iconData.node
    .map(([tag, props]) => `<${tag} ${attrs(props)}/>`)
    .join("")
  // GPUI tints SVG icons with the text color, so the stroke only needs to be
  // opaque; width 2 and round caps match lucide's defaults.
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${body}</svg>\n`
  writeFileSync(join(out, `${file}.svg`), svg)
}
process.stdout.write(`wrote ${written.size} icons to ${out}\n`)
