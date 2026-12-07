import type { ClipRow } from "@alloy/api"
import { useMemo } from "react"

import { type ClipCardHiddenField, ClipCardTrigger } from "./clip-card-trigger"
import { ClipGrid } from "./clip-grid"
import { clipListEntry, ClipListProvider } from "./clip-list-context"

type ClipCardListProps = {
  rows: readonly ClipRow[]
  isOwnedByViewer?: (row: ClipRow) => boolean
  listKey?: string
  hide?: ClipCardHiddenField
}

export function ClipCardList({
  rows,
  isOwnedByViewer,
  listKey,
  hide,
}: ClipCardListProps) {
  const entries = useMemo(() => rows.map(clipListEntry), [rows])
  // Screenshots keep their own shapes, so a list with any becomes a
  // gallery of columns; clips in it stay 16:9.
  const masonry = useMemo(
    () =>
      rows.some((row) => row.mediaKind === "image")
        ? rows.map((row) =>
            row.mediaKind === "image" && row.width && row.height
              ? row.width / row.height
              : 16 / 9,
          )
        : undefined,
    [rows],
  )
  const grid = (
    <ClipGrid masonry={masonry}>
      {rows.map((row) => (
        <ClipCardTrigger
          key={row.id}
          row={row}
          metaVariant={masonry ? "gallery" : "default"}
          showVisibilityStatus={isOwnedByViewer?.(row) ?? false}
          hide={hide}
        />
      ))}
    </ClipGrid>
  )
  if (!listKey) return grid
  return (
    <ClipListProvider listKey={listKey} entries={entries}>
      {grid}
    </ClipListProvider>
  )
}
