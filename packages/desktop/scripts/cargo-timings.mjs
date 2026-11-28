import { appendFileSync, readFileSync } from "node:fs"
import { join } from "node:path"

import { workspaceDir } from "./obs-runtime.mjs"

// Digests the report `cargo build --timings` writes: the totals, the chain of
// crates that set the build's length, and the slowest crates, as Markdown on
// stdout and, in GitHub Actions, in the job summary.
//
//   node packages/desktop/scripts/cargo-timings.mjs [report.html] [--top N]

const args = process.argv.slice(2)
const topIndex = args.indexOf("--top")
const top = topIndex === -1 ? 15 : Number(args.splice(topIndex, 2)[1])
const report =
  args[0] ??
  join(
    process.env.CARGO_TARGET_DIR ?? join(workspaceDir, "target"),
    "cargo-timings",
    "cargo-timing.html",
  )

const html = readFileSync(report, "utf8")
const units = constant(html, "UNIT_DATA")
const summary = Object.fromEntries(
  [...html.matchAll(/<td>([^<]+):<\/td>\s*<td>([^<]*)<\/td>/g)].map(
    ([, key, value]) => [key, value],
  ),
)

const markdown = [
  `### Cargo timings: ${summary.Profile ?? "build"}`,
  "",
  `${summary["Total time"] ?? "?"} for ${units.length} units, at most ${summary["Max concurrency"] ?? "?"}.`,
  "",
  "**Critical path**, each crate waiting on the one before. _Waited_ is time",
  "it was ready but every job slot was busy.",
  "",
  "| Crate | Target | Starts | Waited | Takes |",
  "| --- | --- | ---: | ---: | ---: |",
  ...criticalPath(units).map(
    ({ unit, ready }) =>
      `| ${label(unit)} | ${target(unit)} | ${seconds(unit.start)} | ${seconds(Math.max(0, unit.start - ready))} | ${seconds(unit.duration)} |`,
  ),
  "",
  `**Slowest ${top} units:**`,
  "",
  "| Crate | Target | Takes | Frontend | Codegen |",
  "| --- | --- | ---: | ---: | ---: |",
  ...units
    .toSorted((a, b) => b.duration - a.duration)
    .slice(0, top)
    .map((unit) => {
      const frontend = section(unit, "frontend")
      const codegen = section(unit, "codegen")
      return `| ${label(unit)} | ${target(unit)} | ${seconds(unit.duration)} | ${frontend === null ? "" : seconds(frontend)} | ${codegen === null ? "" : seconds(codegen)} |`
    }),
  "",
].join("\n")

process.stdout.write(markdown)
if (process.env.GITHUB_STEP_SUMMARY) {
  appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${markdown}\n`)
}

/** Parses `const NAME = <json>;` from the report's script. */
function constant(source, name) {
  const match = source.match(new RegExp(`const ${name} = (.*?);\\n`, "s"))
  if (!match) {
    throw new Error(`${report} has no ${name}; is it a cargo timings report?`)
  }
  return JSON.parse(match[1])
}

/**
 * Walks back from the unit that finished last through the unit whose
 * completion, or whose metadata for pipelined crates, let each one start,
 * with the time each became ready.
 */
function criticalPath(all) {
  const blocker = new Map()
  for (const unit of all) {
    const end = unit.start + unit.duration
    const metadata =
      unit.start + (sectionEnd(unit, "frontend") ?? unit.duration)
    for (const index of unit.unblocked_units ?? []) {
      blocker.set(index, { unit, ready: end })
    }
    for (const index of unit.unblocked_rmeta_units ?? []) {
      if (!blocker.has(index)) blocker.set(index, { unit, ready: metadata })
    }
  }
  let unit = all.reduce((last, next) =>
    next.start + next.duration > last.start + last.duration ? next : last,
  )
  const path = []
  while (unit && !path.some((entry) => entry.unit === unit)) {
    const before = blocker.get(unit.i)
    path.unshift({ unit, ready: before?.ready ?? 0 })
    unit = before?.unit
  }
  return path
}

/** The duration of a compiler section, when cargo recorded sections. */
function section(unit, name) {
  const entry = unit.sections?.find(([key]) => key === name)
  return entry ? entry[1].end - entry[1].start : null
}

function sectionEnd(unit, name) {
  return unit.sections?.find(([key]) => key === name)?.[1].end ?? null
}

function label(unit) {
  return `${unit.name} ${unit.version}`
}

function target(unit) {
  return unit.target.trim().replaceAll('"', "") || "lib"
}

function seconds(value) {
  return `${value.toFixed(1)}s`
}
