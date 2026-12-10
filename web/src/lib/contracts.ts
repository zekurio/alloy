// Plain runtime values the web app used from the legacy `@alloy/contracts`
// package. The legacy package built these with its own schema library; the new
// app does not ship that library, so schema-backed values are hand-written
// while keeping the same names and shapes.

import type {
  AccentColors,
  LimitsConfig,
  ThemeMode,
  ThemePreferences,
  UploadLimits,
  UserThemeColors,
} from "@/api/schema.gen"

export type {
  AccountRecovery,
  AdminConfig as AdminRuntimeConfig,
  AdminPasskeyLink as PasskeyLink,
  AccentColors as ThemeAccents,
  MediaFilter,
  NewRecoveryKey,
  SaveMyThemeRequest as UserThemeInput,
  ThemeMode,
  ThemePreferences as SyncedThemePreferences,
  UploadLimits,
  UserTheme,
  UserThemeAppearance as ThemeAppearance,
  WebhookProvider,
} from "@/api/schema.gen"

// --- JSON values -----------------------------------------------------------

type ContractJsonPrimitive = string | number | boolean | null | undefined

export type ContractJsonValue =
  | ContractJsonPrimitive
  | ContractJsonValue[]
  | { [key: string]: ContractJsonValue }

export function isObjectRecord(
  value: unknown,
): value is Record<string, ContractJsonValue> {
  return typeof value === "object" && value !== null && !Array.isArray(value)
}

export function isStringValue(value: unknown): value is string {
  return typeof value === "string"
}

export function isFiniteNumberValue(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value)
}

// --- Errors ----------------------------------------------------------------

/** The trimmed message a thrown value carries, or null when it has none. */
export function messageFromUnknown(cause: unknown): string | null {
  const message = rawMessage(cause)?.trim()
  return message ? message : null
}

function rawMessage(cause: unknown): string | null {
  if (isStringValue(cause)) return cause
  if (cause instanceof Error) return cause.message
  if (isObjectRecord(cause) && isStringValue(cause.message)) {
    return cause.message
  }
  return null
}

// --- Colours ---------------------------------------------------------------

export function stableHash(seed: string | number): number {
  const value = String(seed)
  let hash = 0
  for (let i = 0; i < value.length; i++) {
    hash = (hash * 31 + value.charCodeAt(i)) >>> 0
  }
  return hash
}

export function stableHue(seed: string | number): number {
  return stableHash(seed) % 360
}

/**
 * Convert an OKLCH colour to an sRGB hex string.
 *
 * The app styles in OKLCH so hues at equal lightness/chroma read as equally
 * bright — with HSL, yellows and greens visibly outshine blues, which is
 * obvious once a set of per-game accents sits side by side. External consumers
 * (a `theme-color` meta tag, say) only understand hex, so the conversion has to
 * happen somewhere; doing it here keeps one colour model in the codebase.
 */
export function oklchToHex(
  lightness: number,
  chroma: number,
  hueDegrees: number,
): string {
  const hue = (hueDegrees * Math.PI) / 180
  const a = chroma * Math.cos(hue)
  const b = chroma * Math.sin(hue)

  // OKLab -> approximate cone responses -> linear sRGB (Björn Ottosson).
  const l = (lightness + 0.3963377774 * a + 0.2158037573 * b) ** 3
  const m = (lightness - 0.1055613458 * a - 0.0638541728 * b) ** 3
  const s = (lightness - 0.0894841775 * a - 1.291485548 * b) ** 3

  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ]
    .map((channel) => {
      // Out-of-gamut values are clipped, which is fine for accent colours.
      const srgb =
        channel <= 0.0031308
          ? 12.92 * channel
          : 1.055 * channel ** (1 / 2.4) - 0.055
      const byte = Math.round(Math.min(1, Math.max(0, srgb)) * 255)
      return byte.toString(16).padStart(2, "0")
    })
    .join("")
    .replace(/^/, "#")
}

// --- Games -----------------------------------------------------------------

/** Synthetic game collection containing public clips without a game id. */
export const UNCATEGORISED_GAME_ID = "00000000-0000-4000-8000-000000000000"
export const UNCATEGORISED_GAME_SLUG = "uncategorised"

// --- Media -----------------------------------------------------------------

export const ACCEPTED_MEDIA_CONTENT_TYPES = [
  "video/mp4",
  "image/jpeg",
  "image/png",
  "image/webp",
] as const
export type AcceptedMediaContentType =
  (typeof ACCEPTED_MEDIA_CONTENT_TYPES)[number]

export const MEDIA_FILTERS = ["all", "video", "image"] as const

// --- Tags ------------------------------------------------------------------

/** Longest a single hashtag may be, in characters (after sanitizing). */
export const CLIP_TAG_MAX_LENGTH = 50
/** Most hashtags a single clip may carry. */
export const CLIP_TAGS_MAX = 10

/**
 * Canonicalize a raw hashtag into its stored form: drop a leading `#`, strip
 * anything that isn't a letter/number/underscore, and lowercase so `#Ace` and
 * `#ace` collapse to one tag. Returns the bare tag, truncated to the max
 * length, or an empty string if nothing usable remains.
 */
export function sanitizeTag(value: string): string {
  return value
    .replace(/^#+/, "")
    .replace(/[^\p{L}\p{N}_]/gu, "")
    .toLowerCase()
    .slice(0, CLIP_TAG_MAX_LENGTH)
}

/**
 * Sanitize, de-duplicate, and cap a list of raw hashtags into the canonical
 * tag list persisted on a clip. Empty results are dropped; order of first
 * appearance is preserved.
 */
export function normalizeTags(values: readonly string[]): string[] {
  const seen = new Set<string>()
  const tags: string[] = []
  for (const value of values) {
    const tag = sanitizeTag(value)
    if (!tag || seen.has(tag)) continue
    seen.add(tag)
    tags.push(tag)
    if (tags.length >= CLIP_TAGS_MAX) break
  }
  return tags
}

// --- Shared links ----------------------------------------------------------

/**
 * The canonical public link for a clip. Every clip lives under a game, and
 * clips without one under the uncategorised group.
 */
export function clipShareUrl(
  clipId: string,
  gameSlug: string | null,
  origin: string,
): string {
  const path = `/games/${encodeURIComponent(gameSlug ?? UNCATEGORISED_GAME_SLUG)}/clips/${encodeURIComponent(clipId)}`
  return new URL(path, origin).toString()
}

// --- Renditions ------------------------------------------------------------

/**
 * Auto-derived rendition names for a set of tiers/steps, in input order.
 * Base name is `${height}p`; fps is appended only when tiers of the same
 * height differ in fps, and the codec suffix only when names still collide
 * (same height and fps) — minimal disambiguation, so names stay stable
 * URL-safe slugs like "1080p", "1080p60", or "1080p-hevc".
 */
export function deriveRenditionNames(
  entries: readonly { height: number; fps: number; codec: string }[],
): string[] {
  const fpsByHeight = new Map<number, Set<number>>()
  for (const entry of entries) {
    const fpsSet = fpsByHeight.get(entry.height) ?? new Set<number>()
    fpsSet.add(entry.fps)
    fpsByHeight.set(entry.height, fpsSet)
  }
  const baseName = (entry: { height: number; fps: number }) =>
    (fpsByHeight.get(entry.height)?.size ?? 0) > 1
      ? `${entry.height}p${entry.fps}`
      : `${entry.height}p`
  const counts = new Map<string, number>()
  for (const entry of entries) {
    const name = baseName(entry)
    counts.set(name, (counts.get(name) ?? 0) + 1)
  }
  return entries.map((entry) => {
    const name = baseName(entry)
    return (counts.get(name) ?? 0) > 1 ? `${name}-${entry.codec}` : name
  })
}

/**
 * Orders renditions best first: taller, then higher frame rate. Ties (tiers
 * that differ only in codec) compare equal, so a stable sort keeps their
 * order. The admin ladder, the encoder, and the player menu all list
 * renditions in this order.
 */
export function compareRenditions(
  a: { height: number; fps: number },
  b: { height: number; fps: number },
): number {
  return b.height - a.height || b.fps - a.fps
}

// --- Auth ------------------------------------------------------------------

export const USERNAME_MIN_LENGTH = 1
export const USERNAME_MAX_LENGTH = 24

// Display names are optional and free-form, so they get more room than the
// handle. Clearing one is sending an empty string, which stores null.
export const DISPLAY_NAME_MAX_LENGTH = 48

export const AUTH_ERROR_CODES = {
  accountReactivationRequired: "account_reactivation_required",
  accountBanned: "account_banned",
} as const
export type AuthErrorCode =
  (typeof AUTH_ERROR_CODES)[keyof typeof AUTH_ERROR_CODES]

/**
 * Login page query flag set by an OIDC sign-in whose username claim matched an
 * existing user. It only tells the page to look up the pending OAuth link,
 * which decides what shows.
 */
export const OAUTH_LINK_QUERY_KEY = "link"

// --- Webhooks --------------------------------------------------------------

/**
 * Where a webhook delivers. Discord and Fluxer receive a message containing
 * the clip link; "generic" receives a signed JSON envelope.
 */
export const WEBHOOK_PROVIDERS = ["discord", "fluxer", "generic"] as const

// --- Themes ----------------------------------------------------------------

export const THEME_MODES = ["system", "light", "dark"] as const
export const THEME_APPEARANCES = ["light", "dark"] as const

/** The roles a theme colors, in the order editors list them. */
export const THEME_COLOR_ROLES = [
  "background",
  "surface",
  "surfaceRaised",
  "surfaceSunken",
  "input",
  "border",
  "borderStrong",
  "borderEmphasis",
  "text",
  "textMuted",
  "textDim",
  "textFaint",
  "accent",
  "accentForeground",
  "accentHover",
  "accentActive",
  "accentDim",
  "success",
  "warning",
  "danger",
  "info",
  "live",
] as const satisfies readonly (keyof UserThemeColors)[]
export type ThemeColorRole = (typeof THEME_COLOR_ROLES)[number]

export const NO_THEME_ACCENTS: Readonly<AccentColors> = Object.freeze({
  light: null,
  dark: null,
})

export const THEME_NAME_MAX_LENGTH = 48
export const THEME_VARIANT_NAME_MAX_LENGTH = 32
export const MAX_USER_THEMES = 50
/** Room for a light variant and several dark ones, as Catppuccin has. */
export const MAX_THEME_VARIANTS = 8

const HEX_COLOR_RE = /^#[0-9a-f]{6}$/
const THEME_VARIANT_ID_RE = /^[a-z0-9][a-z0-9:-]{0,79}$/
const USER_THEME_ID_RE = /^custom-[0-9a-f]{8,32}$/
const USER_THEME_VARIANT_ID_RE = /^[a-z0-9]{1,16}$/

// --- Upload limits ---------------------------------------------------------

// Bound memory use even when an administrator raises an upload limit.
export const UPLOAD_MAX_BYTES = 1024 * 1024 * 1024
export const UPLOAD_MAX_PIXELS = 256_000_000

export const DEFAULT_UPLOAD_LIMITS: UploadLimits = {
  screenshotMaxBytes: 50 * 1024 * 1024,
  screenshotMaxPixels: 64_000_000,
  avatarMaxBytes: 5 * 1024 * 1024,
  bannerMaxBytes: 10 * 1024 * 1024,
  gameAssetMaxBytes: 10 * 1024 * 1024,
}

export const UPLOAD_TTL_MIN_SEC = 60
export const UPLOAD_TTL_MAX_SEC = 24 * 60 * 60

// --- Minimal schema objects ------------------------------------------------

// The legacy package validated stored values with its own schema library.
// These keep the same `safeParse` surface for the checks the web app performs,
// without porting that library.

type SafeParseResult<T> =
  | { readonly success: true; readonly data: T }
  | { readonly success: false }

interface Schema<T> {
  safeParse(value: unknown): SafeParseResult<T>
}

function schema<T>(parse: (value: unknown) => T | null): Schema<T> {
  return {
    safeParse(value) {
      const data = parse(value)
      return data === null ? { success: false } : { success: true, data }
    },
  }
}

function regexSchema(pattern: RegExp): Schema<string> {
  return schema((value) =>
    typeof value === "string" && pattern.test(value) ? value : null,
  )
}

function isNullableHexColor(value: unknown): value is string | null {
  return (
    value === null || (typeof value === "string" && HEX_COLOR_RE.test(value))
  )
}

function isThemeMode(value: unknown): value is ThemeMode {
  return THEME_MODES.some((candidate) => candidate === value)
}

function parseThemeAccents(value: unknown): AccentColors | null {
  if (!isObjectRecord(value)) return null
  const { light, dark } = value
  if (!isNullableHexColor(light) || !isNullableHexColor(dark)) return null
  return { light, dark }
}

export const ThemeAccentsSchema = schema(parseThemeAccents)

function parseSyncedThemePreferences(value: unknown): ThemePreferences | null {
  if (!isObjectRecord(value)) return null
  const { mode, light, dark } = value
  if (
    !isThemeMode(mode) ||
    typeof light !== "string" ||
    !THEME_VARIANT_ID_RE.test(light) ||
    typeof dark !== "string" ||
    !THEME_VARIANT_ID_RE.test(dark)
  ) {
    return null
  }
  return { mode, light, dark }
}

export const SyncedThemePreferencesSchema = schema(parseSyncedThemePreferences)

export const UserThemeIdSchema = regexSchema(USER_THEME_ID_RE)
export const UserThemeVariantIdSchema = regexSchema(USER_THEME_VARIANT_ID_RE)

function isPositiveIntUpTo(value: unknown, max: number): value is number {
  return (
    typeof value === "number" &&
    Number.isSafeInteger(value) &&
    value > 0 &&
    value <= max
  )
}

function intOrDefault(
  value: ContractJsonValue,
  fallback: number,
  max: number,
): number | null {
  if (value === undefined) return fallback
  return isPositiveIntUpTo(value, max) ? value : null
}

function parseUploadLimits(value: unknown): UploadLimits | null {
  if (!isObjectRecord(value)) return null
  const screenshotMaxBytes = intOrDefault(
    value.screenshotMaxBytes,
    DEFAULT_UPLOAD_LIMITS.screenshotMaxBytes,
    UPLOAD_MAX_BYTES,
  )
  const screenshotMaxPixels = intOrDefault(
    value.screenshotMaxPixels,
    DEFAULT_UPLOAD_LIMITS.screenshotMaxPixels,
    UPLOAD_MAX_PIXELS,
  )
  const avatarMaxBytes = intOrDefault(
    value.avatarMaxBytes,
    DEFAULT_UPLOAD_LIMITS.avatarMaxBytes,
    UPLOAD_MAX_BYTES,
  )
  const bannerMaxBytes = intOrDefault(
    value.bannerMaxBytes,
    DEFAULT_UPLOAD_LIMITS.bannerMaxBytes,
    UPLOAD_MAX_BYTES,
  )
  const gameAssetMaxBytes = intOrDefault(
    value.gameAssetMaxBytes,
    DEFAULT_UPLOAD_LIMITS.gameAssetMaxBytes,
    UPLOAD_MAX_BYTES,
  )
  if (
    screenshotMaxBytes === null ||
    screenshotMaxPixels === null ||
    avatarMaxBytes === null ||
    bannerMaxBytes === null ||
    gameAssetMaxBytes === null
  ) {
    return null
  }
  return {
    screenshotMaxBytes,
    screenshotMaxPixels,
    avatarMaxBytes,
    bannerMaxBytes,
    gameAssetMaxBytes,
  }
}

export const UploadLimitsSchema = schema(parseUploadLimits)

function isIntBetween(
  value: unknown,
  min: number,
  max: number,
): value is number {
  return (
    typeof value === "number" &&
    Number.isSafeInteger(value) &&
    value >= min &&
    value <= max
  )
}

function parseLimitsConfig(value: unknown): LimitsConfig | null {
  if (!isObjectRecord(value)) return null
  const quota =
    value.defaultStorageQuotaBytes === undefined
      ? null
      : value.defaultStorageQuotaBytes
  if (quota !== null && !isPositiveIntUpTo(quota, Number.MAX_SAFE_INTEGER)) {
    return null
  }
  const ttl = value.uploadTtlSec === undefined ? 900 : value.uploadTtlSec
  if (!isIntBetween(ttl, UPLOAD_TTL_MIN_SEC, UPLOAD_TTL_MAX_SEC)) return null
  return { defaultStorageQuotaBytes: quota, uploadTtlSec: ttl }
}

export const LimitsConfigSchema = schema(parseLimitsConfig)
