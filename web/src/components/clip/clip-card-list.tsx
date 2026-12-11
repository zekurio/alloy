import { createMemo, For, Show } from "solid-js"

import type { ClipRow } from "@/lib/clip-queries"

import { type ClipCardHiddenField, ClipCardTrigger } from "./clip-card-trigger"
import { ClipGrid } from "./clip-grid"
import {
  clipListEntry,
  type ClipListMore,
  ClipListProvider,
} from "./clip-list-context"

type ClipCardListProps = {
  rows: readonly ClipRow[]
  isOwnedByViewer?: (row: ClipRow) => boolean
  listKey?: string
  hide?: ClipCardHiddenField
  /**
   * The page's paged list (`more={list}`), so the viewer opened from a card
   * can load the next page as it steps toward the end.
   */
  more?: ClipListMore
}

export function ClipCardList(props: ClipCardListProps) {
  const entries = createMemo(() => props.rows.map(clipListEntry))
  const grid = () => (
    <ClipGrid>
      <For each={props.rows} keyed={(row) => row.id}>
        {(row) => (
          <ClipCardTrigger
            row={row()}
            showVisibilityStatus={props.isOwnedByViewer?.(row()) ?? false}
            hide={props.hide}
          />
        )}
      </For>
    </ClipGrid>
  )
  return (
    <Show when={props.listKey} fallback={grid()}>
      {(listKey) => (
        <ClipListProvider
          listKey={listKey()}
          entries={entries()}
          more={props.more}
        >
          {grid()}
        </ClipListProvider>
      )}
    </Show>
  )
}
