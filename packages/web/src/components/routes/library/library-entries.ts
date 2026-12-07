import type { ClipPrivacy, ClipRow } from "@alloy/api"
import type { MediaFilter } from "@alloy/contracts"

import { gameNameKey, type LibraryGroupView } from "./library-data"

/** Which uploads the library shows by who can see them. */
export type LibraryVisibility = "any" | ClipPrivacy

/**
 * The uploaded clips the library grid shows for its filters, in the server's
 * listing order.
 */
export function filterLibraryClips(
  rows: ClipRow[],
  {
    active,
    media,
    visibility = "any",
    query: rawQuery,
  }: {
    active: LibraryGroupView | null
    media: MediaFilter
    visibility?: LibraryVisibility
    query: string
  },
): ClipRow[] {
  const query = rawQuery.trim().toLowerCase()
  return rows.filter((row) => {
    if (media !== "all" && row.mediaKind !== media) return false
    if (visibility !== "any" && row.privacy !== visibility) return false
    if (active) {
      const gameName = row.gameRef?.name ?? row.game
      if (active.kind === "no-game") {
        if (gameName) return false
      } else if (active.nameKey !== gameNameKey(gameName ?? "")) {
        return false
      }
    }
    if (!query) return true
    return [
      row.title,
      row.gameRef?.name ?? row.game ?? "",
      row.description ?? "",
    ]
      .join(" ")
      .toLowerCase()
      .includes(query)
  })
}
