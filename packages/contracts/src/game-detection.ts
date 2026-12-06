/**
 * Wire contract for the server-delivered desktop game detection catalog
 * (`GET /api/desktop/game-detections`).
 */

export const GAME_DETECTION_CATALOG_SCHEMA_VERSION = 2 as const

export type GameDetectionRuleOs = "win32" | "linux"

export interface GameDetectionRule {
  /** Normalized lowercase forward-slash path suffix, or bare basename when `exactName` is true. */
  path: string
  os: GameDetectionRuleOs
  /** Discord's `>` prefix: match only on the executable basename, not a directory suffix. */
  exactName?: boolean
  /** Optional whole-word command-line substring required to match. */
  args?: string
  /** True for Discord `is_launcher` entries; suppresses fallback matching (e.g. Steam AppId). */
  isLauncher?: boolean
}

export interface GameDetectionEntry {
  id: string
  name: string
  iconHash?: string
  steamAppIds?: string[]
  rules?: GameDetectionRule[]
}

export interface GameDetectionCatalog {
  schemaVersion: typeof GAME_DETECTION_CATALOG_SCHEMA_VERSION
  generatedAt: string
  games: GameDetectionEntry[]
}
