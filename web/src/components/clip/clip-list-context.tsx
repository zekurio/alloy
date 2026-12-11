import type { JSX } from "@solidjs/web"
import {
  createContext,
  createMemo,
  createSignal,
  useContext,
  type Accessor,
} from "solid-js"

import type { ClipRow } from "@/lib/clip-queries"
import { UNCATEGORISED_GAME_SLUG } from "@/lib/contracts"
import type { InfiniteList } from "@/lib/infinite-list"

export interface ClipListEntry {
  id: string
  gameId: string | null
  row?: ClipRow
}

export function clipListEntry(row: ClipRow): ClipListEntry & { row: ClipRow } {
  return {
    id: row.id,
    gameId: row.gameRef?.slug ?? UNCATEGORISED_GAME_SLUG,
    row,
  }
}

/**
 * The "load more" half of a paged list: pass the page's `InfiniteList`
 * (`more={list}`) so the viewer can fetch the next page as it nears the end.
 */
export type ClipListMore = Pick<
  InfiniteList<unknown>,
  "hasMore" | "loadingMore" | "loadMore"
>

/** How close to the last loaded entry `loadMoreNear` asks for the next page. */
const LOAD_MORE_WITHIN = 3

export interface ClipListContextValue {
  /** Ordered entries for the list the current modal is part of (reactive). */
  readonly entries: readonly ClipListEntry[]
  /** Stable key so consumers can tell lists apart. */
  readonly key: string
  /** Resolves the next entry in the list (or `null` when at the end). */
  nextOf(clipId: string): ClipListEntry | null
  /** Resolves the previous entry in the list (or `null` when at the start). */
  prevOf(clipId: string): ClipListEntry | null
  /** Whether a further page exists beyond `entries`. */
  hasMore(): boolean
  /** Whether the next page is being fetched. */
  loadingMore(): boolean
  /** Appends the next page to the page's list (and so to `entries`). */
  loadMore(): Promise<void>
  /**
   * Loads the next page when `clipId` is among the last few loaded entries
   * and more exist. Call it when the viewer shows a clip (from an effect's
   * apply or a handler), so stepping forward never runs out early.
   */
  loadMoreNear(clipId: string): void
}

function createClipList(
  listKey: Accessor<string>,
  entries: Accessor<readonly ClipListEntry[]>,
  more: Accessor<ClipListMore | undefined>,
): ClipListContextValue {
  const index = createMemo(() => {
    const map = new Map<string, number>()
    for (const [i, entry] of entries().entries()) map.set(entry.id, i)
    return map
  })
  const hasMore = () => more()?.hasMore() ?? false
  const loadMore = () => more()?.loadMore() ?? Promise.resolve()

  return {
    get entries() {
      return entries()
    },
    get key() {
      return listKey()
    },
    nextOf(clipId) {
      const i = index().get(clipId)
      if (i === undefined) return null
      return entries()[i + 1] ?? null
    },
    prevOf(clipId) {
      const i = index().get(clipId)
      if (i === undefined) return null
      return entries()[i - 1] ?? null
    },
    hasMore,
    loadingMore: () => more()?.loadingMore() ?? false,
    loadMore,
    loadMoreNear(clipId) {
      const i = index().get(clipId)
      if (i === undefined || !hasMore()) return
      if (entries().length - 1 - i < LOAD_MORE_WITHIN) void loadMore()
    },
  }
}

const ClipListContext = createContext<ClipListContextValue | null>(null)

export function ClipListProvider(props: {
  listKey: string
  entries: readonly ClipListEntry[]
  /** The page's paged list, so the viewer can load past the loaded end. */
  more?: ClipListMore
  children?: JSX.Element
}) {
  const value = createClipList(
    () => props.listKey,
    () => props.entries,
    () => props.more,
  )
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
