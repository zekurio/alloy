/*
 * State attributes: Base UI (legacy) -> UI SDK. Overlay and form-control
 * wrappers style these, and the `data-open` / `data-closed` /
 * `data-checked` / `data-disabled` / `data-active` custom variants in
 * styles/shadcn-compat.css accept both spellings where they exist.
 *
 * - Popup content: `data-open`, `data-closed`, `data-starting-style`,
 *   `data-ending-style`, `data-side`, `data-align` are the same.
 * - Popup triggers: Base UI `data-popup-open` -> UI SDK `data-open` (and
 *   `data-closed` while closed). There is no `data-popup-open`.
 * - Items: `data-highlighted`, `data-disabled`, `data-selected`,
 *   `data-checked` / `data-unchecked`, `data-indeterminate`, `data-pressed`
 *   are the same; all are presence attributes.
 * - Drawer: Base UI `data-swiping` -> UI SDK `data-dragging`; Base UI's
 *   `data-swipe-dismiss` and the `--drawer-swipe-movement-*` /
 *   `--drawer-snap-point-offset` variables have no equivalent (UI SDK moves
 *   the drawer and fades its backdrop itself; it exposes `--drawer-progress`,
 *   `--drawer-dim` and `data-snap-point` instead).
 * - Tooltip: Base UI `data-instant` has no equivalent.
 * - Field: UI SDK adds `data-invalid`, `data-valid`, `data-focused`,
 *   `data-required` on every field part (presence attributes). The design
 *   system's Field is plain markup and keys off `data-invalid="true"` that
 *   callers set themselves.
 * - CSS variables `--anchor-width`, `--anchor-height`, `--available-height`,
 *   `--available-width` and `--transform-origin` keep their names.
 * - `data-slot`: a UI SDK part always keeps its own slot and ignores one
 *   passed in. Base UI-era names the wrappers set by hand change with it:
 *   `dialog-overlay` -> `dialog-backdrop`, `drawer-overlay` ->
 *   `drawer-backdrop`, `dropdown-menu-*` -> `menu-*`. `button`, `avatar*`,
 *   `progress*`, `separator`, `dialog-content`, `drawer-content`,
 *   `popover-content`, `select-*`, `tooltip-content`, `checkbox`, `switch`,
 *   `slider*` keep their names.
 */

/** Anything `cn` accepts: strings, falsy values, nested arrays, and `{ class: on }` maps. */
export type ClassValue =
  | string
  | number
  | bigint
  | boolean
  | null
  | undefined
  | ClassDictionary
  | readonly ClassValue[]

export interface ClassDictionary {
  [className: string]: boolean | null | undefined
}

/**
 * A UI SDK part's props with `class` narrowed to what `cn` merges (UI SDK
 * also takes a function of the part's state, which a wrapper that adds its
 * own classes can't merge).
 */
export type WithClass<Props> = Omit<Props, "class"> & { class?: ClassValue }

/**
 * Joins class names and resolves Tailwind conflicts so the last utility of a
 * kind wins: `cn("px-3 h-9", props.class)` with `px-4` passed in keeps only
 * `px-4`. See `mergeClassTokens` for which utility groups conflict.
 */
export function cn(...inputs: ClassValue[]): string {
  const tokens: string[] = []
  collectTokens(inputs, tokens)
  if (tokens.length < 2) return tokens.join(" ")

  const key = tokens.join(" ")
  const cached = mergeCache.get(key)
  if (cached !== undefined) return cached
  const merged = mergeClassTokens(tokens).join(" ")
  if (mergeCache.size >= MERGE_CACHE_LIMIT) mergeCache.clear()
  mergeCache.set(key, merged)
  return merged
}

/** Joins class names without resolving conflicts (what `cva` builds with). */
export function cx(...inputs: ClassValue[]): string {
  const tokens: string[] = []
  collectTokens(inputs, tokens)
  return tokens.join(" ")
}

export function sliderValue(
  value: number | readonly number[],
  fallback = 0,
): number {
  return isSliderRange(value) ? (value[0] ?? fallback) : value
}

function isSliderRange(
  value: number | readonly number[],
): value is readonly number[] {
  return Array.isArray(value)
}

// --- Token collection -------------------------------------------------------

const MERGE_CACHE_LIMIT = 1024
const mergeCache = new Map<string, string>()

function collectTokens(value: ClassValue, out: string[]): void {
  if (value === null || value === undefined || value === false) return
  if (value === true) return
  if (typeof value === "string") {
    for (const token of value.split(/\s+/)) if (token) out.push(token)
    return
  }
  if (typeof value === "number" || typeof value === "bigint") {
    if (value) out.push(String(value))
    return
  }
  if (isClassList(value)) {
    for (const entry of value) collectTokens(entry, out)
    return
  }
  for (const [name, on] of Object.entries(value)) {
    if (on) collectTokens(name, out)
  }
}

function isClassList(
  value: ClassDictionary | readonly ClassValue[],
): value is readonly ClassValue[] {
  return Array.isArray(value)
}

// --- Conflict resolution ----------------------------------------------------

/**
 * Keeps the last class of each conflict group under the same variants and
 * importance, and drops earlier ones that a later class covers (`p-2` covers
 * `px-*` and `pt-*`; `size-*` covers `w-*` and `h-*`; `rounded-*` covers
 * `rounded-t-*`). Classes it doesn't recognise are always kept.
 */
export function mergeClassTokens(tokens: readonly string[]): string[] {
  const kept: string[] = []
  const taken = new Set<string>()
  for (let index = tokens.length - 1; index >= 0; index -= 1) {
    const token = tokens[index]
    if (token === undefined) continue
    const parsed = parseClass(token)
    if (!parsed) {
      kept.push(token)
      continue
    }
    const scope = parsed.scope
    const key = `${scope}${parsed.group}`
    if (taken.has(key)) continue
    taken.add(key)
    for (const covered of CONFLICTS.get(parsed.group) ?? []) {
      taken.add(`${scope}${covered}`)
    }
    kept.push(token)
  }
  return kept.toReversed()
}

interface ParsedClass {
  /** Sorted variants plus importance, so `hover:focus:x` and `focus:hover:x` match. */
  scope: string
  group: string
}

function parseClass(token: string): ParsedClass | null {
  const segments = splitVariants(token)
  let utility = segments.pop() ?? ""
  let important = false
  if (utility.startsWith("!")) {
    important = true
    utility = utility.slice(1)
  } else if (utility.endsWith("!")) {
    important = true
    utility = utility.slice(0, -1)
  }
  if (utility.startsWith("-") && /^-[a-z]/.test(utility)) {
    utility = utility.slice(1)
  }
  const group = classGroup(utility)
  if (!group) return null
  const variants = segments.toSorted().join(":")
  return { scope: `${variants}|${important ? "!" : ""}|`, group }
}

/** Splits on `:` outside brackets and parentheses (`has-[a:b]:x`, `[a:b]`). */
function splitVariants(token: string): string[] {
  const segments: string[] = []
  let depth = 0
  let start = 0
  for (let index = 0; index < token.length; index += 1) {
    const char = token[index]
    if (char === "[" || char === "(") depth += 1
    else if (char === "]" || char === ")") depth -= 1
    else if (char === ":" && depth === 0) {
      segments.push(token.slice(start, index))
      start = index + 1
    }
  }
  segments.push(token.slice(start))
  return segments
}

const KEYWORD_GROUPS = new Map<string, string>([
  ...words(
    "display",
    "block inline-block inline flex inline-flex table inline-table table-caption table-cell table-column table-column-group table-footer-group table-header-group table-row-group table-row flow-root grid inline-grid contents list-item hidden",
  ),
  ...words("position", "static fixed absolute relative sticky"),
  ...words("visibility", "visible invisible collapse"),
  ...words("isolation", "isolate isolation-auto"),
  ...words("sr", "sr-only not-sr-only"),
  ...words("text-transform", "uppercase lowercase capitalize normal-case"),
  ...words(
    "text-decoration-line",
    "underline overline line-through no-underline",
  ),
  ...words("font-style", "italic not-italic"),
  ...words("text-overflow", "truncate text-ellipsis text-clip"),
  ...words("font-smoothing", "antialiased subpixel-antialiased"),
  ...words(
    "flex-direction",
    "flex-row flex-row-reverse flex-col flex-col-reverse",
  ),
  ...words("flex-wrap", "flex-wrap flex-wrap-reverse flex-nowrap"),
  ...words("border-collapse", "border-collapse border-separate"),
  ["ring-inset", "ring-inset"],
  ["grow", "grow"],
  ["shrink", "shrink"],
  ["transition", "transition"],
  ["border", "border-w"],
  ["rounded", "rounded"],
  ["shadow", "shadow"],
  ["ring", "ring-w"],
  ["outline", "outline-style"],
])

const ROUNDED_SIDES = [
  "t",
  "r",
  "b",
  "l",
  "s",
  "e",
  "tl",
  "tr",
  "br",
  "bl",
  "ss",
  "se",
  "es",
  "ee",
]
const BORDER_SIDES = ["x", "y", "t", "r", "b", "l", "s", "e"]

for (const side of BORDER_SIDES)
  KEYWORD_GROUPS.set(`border-${side}`, `border-w-${side}`)
for (const side of ROUNDED_SIDES)
  KEYWORD_GROUPS.set(`rounded-${side}`, `rounded-${side}`)

/** Design-system utilities that set several properties; never merged. */
const UNMERGED = new Set(["font-display", "font-narrow"])

/** Prefixes whose value never changes the group, longest first at lookup. */
const SIMPLE_PREFIXES = [
  "p",
  "px",
  "py",
  "pt",
  "pr",
  "pb",
  "pl",
  "ps",
  "pe",
  "m",
  "mx",
  "my",
  "mt",
  "mr",
  "mb",
  "ml",
  "ms",
  "me",
  "gap",
  "gap-x",
  "gap-y",
  "space-x",
  "space-y",
  "w",
  "min-w",
  "max-w",
  "h",
  "min-h",
  "max-h",
  "size",
  "inset",
  "inset-x",
  "inset-y",
  "top",
  "right",
  "bottom",
  "left",
  "start",
  "end",
  "z",
  "order",
  "basis",
  "grow",
  "shrink",
  "opacity",
  "cursor",
  "pointer-events",
  "select",
  "aspect",
  "duration",
  "ease",
  "delay",
  "animate",
  "translate-x",
  "translate-y",
  "scale",
  "scale-x",
  "scale-y",
  "rotate",
  "items",
  "self",
  "justify",
  "justify-items",
  "justify-self",
  "place-items",
  "place-content",
  "place-self",
  "leading",
  "tracking",
  "whitespace",
  "break",
  "line-clamp",
  "overflow",
  "overflow-x",
  "overflow-y",
  "overscroll",
  "appearance",
  "field-sizing",
  "backdrop-blur",
  "blur",
  "col-span",
  "row-span",
  "grid-cols",
  "grid-rows",
  "grid-flow",
  "columns",
  "list",
  "underline-offset",
  "outline-offset",
  "origin",
  "will-change",
  "touch",
  "resize",
  "mix-blend",
  "transition",
  "fill",
  "animation-duration",
  "fill-mode",
  "fade-in",
  "fade-out",
  "zoom-in",
  "zoom-out",
  "slide-in-from-top",
  "slide-in-from-bottom",
  "slide-in-from-left",
  "slide-in-from-right",
  "slide-out-to-top",
  "slide-out-to-bottom",
  "slide-out-to-left",
  "slide-out-to-right",
]

type GroupResolver = (value: string) => string | null

const SPECIAL_PREFIXES = new Map<string, GroupResolver>([
  ["text", textGroup],
  ["bg", backgroundGroup],
  ["font", fontGroup],
  ["flex", (value) => (value ? "flex" : null)],
  ["object", objectGroup],
  ["content", contentGroup],
  ["ring", (value) => (isWidth(value) ? "ring-w" : "ring-color")],
  [
    "ring-offset",
    (value) => (isWidth(value) ? "ring-offset-w" : "ring-offset-color"),
  ],
  ["outline", outlineGroup],
  ["shadow", shadowGroup],
  ["stroke", (value) => (isWidth(value) ? "stroke-w" : "stroke-color")],
  ["decoration", decorationGroup],
  ["border", (value) => borderGroup("", value)],
  ...BORDER_SIDES.map((side): [string, GroupResolver] => [
    `border-${side}`,
    (value) => borderGroup(`-${side}`, value),
  ]),
  ["rounded", () => "rounded"],
  ...ROUNDED_SIDES.map((side): [string, GroupResolver] => [
    `rounded-${side}`,
    () => `rounded-${side}`,
  ]),
])

const PREFIXES = [
  ...new Set([...SIMPLE_PREFIXES, ...SPECIAL_PREFIXES.keys()]),
].toSorted((first, second) => second.length - first.length)

const CONFLICTS = new Map<string, readonly string[]>([
  ["p", ["px", "py", "pt", "pr", "pb", "pl", "ps", "pe"]],
  ["px", ["pr", "pl", "ps", "pe"]],
  ["py", ["pt", "pb"]],
  ["m", ["mx", "my", "mt", "mr", "mb", "ml", "ms", "me"]],
  ["mx", ["mr", "ml", "ms", "me"]],
  ["my", ["mt", "mb"]],
  ["gap", ["gap-x", "gap-y"]],
  ["size", ["w", "h"]],
  [
    "inset",
    ["inset-x", "inset-y", "top", "right", "bottom", "left", "start", "end"],
  ],
  ["inset-x", ["right", "left", "start", "end"]],
  ["inset-y", ["top", "bottom"]],
  ["overflow", ["overflow-x", "overflow-y"]],
  ["scale", ["scale-x", "scale-y"]],
  // A font size sets its line height too, so it replaces an earlier leading.
  ["font-size", ["leading"]],
  ["rounded", ROUNDED_SIDES.map((side) => `rounded-${side}`)],
  ["rounded-t", ["rounded-tl", "rounded-tr"]],
  ["rounded-r", ["rounded-tr", "rounded-br"]],
  ["rounded-b", ["rounded-br", "rounded-bl"]],
  ["rounded-l", ["rounded-tl", "rounded-bl"]],
  ["rounded-s", ["rounded-ss", "rounded-es"]],
  ["rounded-e", ["rounded-se", "rounded-ee"]],
  ["border-w", BORDER_SIDES.map((side) => `border-w-${side}`)],
  ["border-w-x", ["border-w-r", "border-w-l"]],
  ["border-w-y", ["border-w-t", "border-w-b"]],
  ["border-color", BORDER_SIDES.map((side) => `border-color-${side}`)],
  ["border-color-x", ["border-color-r", "border-color-l"]],
  ["border-color-y", ["border-color-t", "border-color-b"]],
])

function classGroup(utility: string): string | null {
  if (UNMERGED.has(utility)) return null
  // Arbitrary property: `[clip-path:inset(0)]`.
  if (utility.startsWith("[")) {
    const colon = utility.indexOf(":")
    return colon > 1 ? `arbitrary:${utility.slice(1, colon)}` : null
  }
  const keyword = KEYWORD_GROUPS.get(utility)
  if (keyword) return keyword

  for (const prefix of PREFIXES) {
    if (!utility.startsWith(`${prefix}-`)) continue
    const value = utility.slice(prefix.length + 1)
    if (!value) continue
    const special = SPECIAL_PREFIXES.get(prefix)
    if (special) {
      const group = special(value)
      if (group) return group
      continue
    }
    return prefix
  }
  return null
}

const FONT_SIZES = new Set([
  "2xs",
  "xs",
  "sm",
  "base",
  "md",
  "lg",
  "xl",
  "2xl",
  "3xl",
  "4xl",
  "5xl",
  "6xl",
  "7xl",
  "8xl",
  "9xl",
])
const FONT_WEIGHTS = new Set([
  "thin",
  "extralight",
  "light",
  "normal",
  "medium",
  "semibold",
  "bold",
  "extrabold",
  "black",
])
const SHADOW_SIZES = new Set([
  "2xs",
  "xs",
  "sm",
  "md",
  "lg",
  "xl",
  "2xl",
  "none",
  "inner",
])
const BG_POSITIONS = new Set([
  "bottom",
  "center",
  "left",
  "left-bottom",
  "left-top",
  "right",
  "right-bottom",
  "right-top",
  "top",
])
const ALIGN_CONTENT = new Set([
  "normal",
  "center",
  "start",
  "end",
  "between",
  "around",
  "evenly",
  "baseline",
  "stretch",
])
const LINE_STYLES = new Set(["solid", "dashed", "dotted", "double"])

function textGroup(value: string): string {
  if (["left", "center", "right", "justify", "start", "end"].includes(value)) {
    return "text-align"
  }
  if (["wrap", "nowrap", "balance", "pretty"].includes(value))
    return "text-wrap"
  const [size = ""] = splitModifier(value)
  if (FONT_SIZES.has(size) || isArbitraryLength(size)) return "font-size"
  return "text-color"
}

function backgroundGroup(value: string): string {
  if (["fixed", "local", "scroll"].includes(value)) return "bg-attachment"
  if (["auto", "cover", "contain"].includes(value)) return "bg-size"
  if (value.startsWith("clip-")) return "bg-clip"
  if (value.startsWith("origin-")) return "bg-origin"
  if (value.startsWith("blend-")) return "bg-blend"
  if (/^(no-)?repeat/.test(value)) return "bg-repeat"
  if (BG_POSITIONS.has(value)) return "bg-position"
  if (/^(none|gradient-|linear-|radial|conic)/.test(value)) return "bg-image"
  if (/^\[(url\(|image:|[a-z-]*gradient\()/.test(value)) return "bg-image"
  return "bg-color"
}

function fontGroup(value: string): string {
  if (FONT_WEIGHTS.has(value) || /^\[(weight:)?\d+\]$/.test(value)) {
    return "font-weight"
  }
  return "font-family"
}

function objectGroup(value: string): string {
  return ["contain", "cover", "fill", "none", "scale-down"].includes(value)
    ? "object-fit"
    : "object-position"
}

function contentGroup(value: string): string {
  return ALIGN_CONTENT.has(value) ? "align-content" : "content"
}

function outlineGroup(value: string): string {
  if (value === "none" || value === "hidden" || LINE_STYLES.has(value)) {
    return "outline-style"
  }
  return isWidth(value) ? "outline-w" : "outline-color"
}

function shadowGroup(value: string): string {
  if (SHADOW_SIZES.has(value)) return "shadow"
  if (value.startsWith("[")) {
    return /^\[(inset_)?-?(\d*\.?\d+[a-z]*|0)_/.test(value)
      ? "shadow"
      : "shadow-color"
  }
  return "shadow-color"
}

function decorationGroup(value: string): string {
  if (LINE_STYLES.has(value) || value === "wavy") return "decoration-style"
  if (value === "auto" || value === "from-font" || isWidth(value)) {
    return "decoration-thickness"
  }
  return "decoration-color"
}

function borderGroup(side: string, value: string): string {
  if (
    !side &&
    (value === "hidden" || value === "none" || LINE_STYLES.has(value))
  ) {
    return "border-style"
  }
  if (!side && value.startsWith("spacing")) return "border-spacing"
  return isWidth(value) ? `border-w${side}` : `border-color${side}`
}

/** `bg-danger/40` -> ["danger", "40"]; brackets are left whole. */
function splitModifier(value: string): string[] {
  if (value.startsWith("[")) {
    const close = value.lastIndexOf("]")
    return [value.slice(0, close + 1), value.slice(close + 2)]
  }
  const slash = value.indexOf("/")
  return slash < 0 ? [value] : [value.slice(0, slash), value.slice(slash + 1)]
}

/** A bare number (`2`), or an arbitrary length (`[1.5px]`, `[length:...]`). */
function isWidth(value: string): boolean {
  return /^\d+(\.\d+)?$/.test(value) || isArbitraryLength(value)
}

function isArbitraryLength(value: string): boolean {
  if (!value.startsWith("[") || !value.endsWith("]")) return false
  const inner = value.slice(1, -1)
  if (inner.startsWith("length:")) return true
  return (
    /^-?\d*\.?\d+(px|r?em|%|ch|ex|lh|vh|vw|vmin|vmax|[sdl]vh|[sdl]vw)$/.test(
      inner,
    ) || /^(calc|min|max|clamp)\(/.test(inner)
  )
}

function words(group: string, list: string): [string, string][] {
  return list.split(" ").map((word) => [word, group])
}
