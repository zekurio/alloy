import { t } from "@alloy/i18n"

import { type ClipRow, getUserClipsPage } from "@/lib/clip-queries"
import { librarySort, parseLibrarySearch } from "@/lib/library-search"
import { parseSearch } from "@/lib/route-search"
import { currentUser } from "@/lib/session"

/** Sentinel filter key for clips that carry no game. */
const LIBRARY_NO_GAME_GROUP_KEY = "::no-game"

/** A game chip in the library filter bar. */
export interface LibraryGroupView {
  key: string
  label: string
  kind: "game" | "no-game"
  iconUrl: string | null
  /** Normalised game name for matching clips; null for the no-game chip. */
  nameKey: string | null
  totalCount: number
}

/**
 * Builds the filter-bar game chips from the uploaded clips, keyed by game
 * name, with every clip that has no game under one no-game chip.
 */
export function buildLibraryGroups(uploaded: ClipRow[]): LibraryGroupView[] {
  const map = new Map<string, LibraryGroupView>()

  for (const row of uploaded) {
    const gameName = row.gameRef?.name ?? row.game
    if (!gameName) {
      const existing = map.get(LIBRARY_NO_GAME_GROUP_KEY)
      if (existing) existing.totalCount += 1
      else {
        map.set(LIBRARY_NO_GAME_GROUP_KEY, {
          key: LIBRARY_NO_GAME_GROUP_KEY,
          label: t("No game"),
          kind: "no-game",
          iconUrl: null,
          nameKey: null,
          totalCount: 1,
        })
      }
      continue
    }
    const nameKey = gameNameKey(gameName)
    const existing = map.get(nameKey)
    const iconUrl = row.gameRef?.iconUrl ?? row.gameRef?.logoUrl ?? null
    if (existing) {
      existing.totalCount += 1
      existing.iconUrl ??= iconUrl
    } else {
      map.set(nameKey, {
        key: nameKey,
        label: gameName,
        kind: "game",
        iconUrl,
        nameKey,
        totalCount: 1,
      })
    }
  }

  return [...map.values()].sort((a, b) => {
    // The catch-all no-game chip sinks to the end; the rest rank by volume.
    if (a.kind === "no-game") return 1
    if (b.kind === "no-game") return -1
    return b.totalCount - a.totalCount || a.label.localeCompare(b.label)
  })
}

export function gameNameKey(name: string): string {
  return name.trim().toLowerCase()
}

/**
 * Starts the library's first page for a `/library` URL, for the route's
 * `preload`; the grid reads the same `query`.
 */
export function preloadLibraryPage(locationSearch: string): void {
  const username = currentUser()?.username
  if (!username) return
  const sort = librarySort(parseLibrarySearch(parseSearch(locationSearch)))
  getUserClipsPage(username, sort, null).catch(() => {
    // The page reads it again and shows the failure.
  })
}
