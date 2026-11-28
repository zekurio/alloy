import type { ClipRow } from "@alloy/api"
import type { MediaFilter } from "@alloy/contracts"

import { gameNameKey, type LibraryGroupView } from "./library-data"

/**
 * The uploaded clips the library grid shows for its filters, in the server's
 * listing order.
 */
export function filterLibraryClips(
  rows: ClipRow[],
  {
    active,
    media,
    query: rawQuery,
  }: {
    active: LibraryGroupView | null
    media: MediaFilter
    query: string
  },
): ClipRow[] {
  const query = rawQuery.trim().toLowerCase()
  return rows.filter((row) => {
    if (media !== "all" && row.mediaKind !== media) return false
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
