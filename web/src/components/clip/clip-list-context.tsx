import type { JSX } from "@solidjs/web"
import {
  createContext,
  createMemo,
  createSignal,
  useContext,
  type Accessor,
} from "solid-js"

import type { ClipRow } from "@/lib/clip-queries"
import type { InfiniteList } from "@/lib/infinite-list"

/**
 * The "load more" half of a paged list: pass the page's `InfiniteList`
 * (`more={list}`) so the viewer can fetch the next page as it nears the end.
 */
export type ClipListMore = Pick<
  InfiniteList<unknown>,
  "hasMore" | "loadMore" | "loadMoreError" | "refreshing"
>

/** How close to the last loaded entry `loadMoreNear` asks for the next page. */
const LOAD_MORE_WITHIN = 3

export interface ClipListContextValue {
  /** Resolves the next entry in the list (or `null` when at the end). */
  nextOf(clipId: string): ClipRow | null
  /** Resolves the previous entry in the list (or `null` when at the start). */
  prevOf(clipId: string): ClipRow | null
  /**
   * Loads the next page when `clipId` is among the last few loaded entries
   * and more exist. Call it when the viewer shows a clip (from an effect's
   * apply or a handler), so stepping forward never runs out early.
   */
  loadMoreNear(clipId: string): void
}

const ClipListContext = createContext<ClipListContextValue | null>(null)

export function ClipListProvider(props: {
  rows: readonly ClipRow[]
  more?: ClipListMore
  children?: JSX.Element
}) {
  const index = createMemo(() => {
    const map = new Map<string, number>()
    for (const [i, entry] of props.rows.entries()) map.set(entry.id, i)
    return map
  })
  const value: ClipListContextValue = {
    nextOf(clipId) {
      const i = index().get(clipId)
      if (i === undefined) return null
      return props.rows[i + 1] ?? null
    },
    prevOf(clipId) {
      const i = index().get(clipId)
      if (i === undefined) return null
      return props.rows[i - 1] ?? null
    },
    loadMoreNear(clipId) {
      const i = index().get(clipId)
      if (
        i === undefined ||
        !props.more?.hasMore() ||
        props.more.refreshing() ||
        props.more.loadMoreError()
      )
        return
      if (props.rows.length - 1 - i < LOAD_MORE_WITHIN)
        void props.more.loadMore()
    },
  }
  return <ClipListContext value={value}>{props.children}</ClipListContext>
}

/**
 * Read the active list from the surrounding provider. Returns `null`
 * when no provider is in scope.
 */
export function useClipList(): ClipListContextValue | null {
  return useContext(ClipListContext)
}

// The list the open viewer steps through; a card sets it when it opens.
const [activeList, setActiveList] = createSignal<ClipListContextValue | null>(
  null,
)

/** Write the active list; `null` clears it. */
export function setActiveClipList(list: ClipListContextValue | null): void {
  setActiveList(() => list)
}

/** The active list (`null` when none), as an accessor. */
export function useActiveClipList(): Accessor<ClipListContextValue | null> {
  return activeList
}
