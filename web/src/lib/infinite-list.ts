import { createMemo, createSignal, isPending, type Accessor } from "solid-js"

import { useChannel, type Channel } from "./channel"

/** One page of a v1 list: `{ items, nextCursor }` (api/README.md, "Lists"). */
export interface Page<Item> {
  items: Item[]
  nextCursor?: string | null
}

/** An in-place change to whatever lists hold the item with this id. */
export type ListEdit<Item> =
  | { id: string; patch: Partial<Item> }
  | { id: string; remove: true }

export interface InfiniteListOptions<Item> {
  /**
   * Fetches one page: `null` for the first, then each `nextCursor`. The
   * first call runs in a memo, so whatever it reads (props, search params)
   * is an input: when one changes the list starts over from page one. Make
   * it a router `query` so the first page is shared, preloadable and
   * revalidated by key.
   */
  page: (cursor: string | null) => Promise<Page<Item>>
  /** Stable id of an item; duplicates across pages are dropped. */
  id: (item: Item) => string
  /** A channel of edits to apply in place (see `ListEdit`). */
  edits?: Channel<ListEdit<Item>>
}

export interface InfiniteList<Item> {
  /**
   * Every loaded item. Async until the first page lands: read it under a
   * `<Loading>`. A refetch keeps the old items on screen until the new first
   * page is in.
   */
  items: Accessor<Item[]>
  /** Whether a further page exists. Async like `items`. */
  hasMore: Accessor<boolean>
  /**
   * The first page is being fetched again (an input changed or its query
   * was revalidated) while the old items stay on screen. Show it (dimmed
   * grid, a spinner): without it the wait is invisible. Read it under the
   * same `<Loading>` as `items`.
   */
  refreshing: Accessor<boolean>
  /** A `loadMore` is in flight. */
  loadingMore: Accessor<boolean>
  /** Why the last `loadMore` failed, until the next one starts. */
  loadMoreError: Accessor<unknown>
  /** Appends the next page; concurrent calls share one request. */
  loadMore: () => Promise<void>
  /** Merges `changes` into the item with this id, wherever it is loaded. */
  patch: (id: string, changes: Partial<Item>) => void
  /** Drops the item with this id. */
  remove: (id: string) => void
}

/** A read's value, or undefined while it is pending or failed. */
function settled<T>(read: () => T): T | undefined {
  try {
    return read()
  } catch {
    return undefined
  }
}

/**
 * A cursor-paged list with "load more":
 *
 *   const list = createInfiniteList({
 *     page: (cursor) => getFeedPage(props.sort, cursor),
 *     id: (clip) => clip.id,
 *     edits: clipListEdits,
 *   })
 *   const sentinel = useInfiniteScrollSentinel(list.loadMore, list.hasMore, list.loadingMore)
 *
 *   <Loading fallback={<GridSkeleton />}>
 *     <For each={list.items()} keyed={(clip) => clip.id}>{(clip) => <ClipCard clip={clip()} />}</For>
 *     <Show when={list.hasMore()}><div ref={sentinel} /></Show>
 *   </Loading>
 *
 * How it stays simple: the first page is an async memo, and everything added
 * on top of it (further pages, in-place edits) is stored with the first page
 * it continued from. When the first page is replaced, because an input
 * changed or its query was revalidated, those additions no longer match and
 * fall away: the list resets without any reset code.
 */
export function createInfiniteList<Item>(
  options: InfiniteListOptions<Item>,
): InfiniteList<Item> {
  const first = createMemo(() => options.page(null))

  const [more, setMore] = createSignal<{
    after: Page<Item>
    pages: Page<Item>[]
  } | null>(null)
  const [edits, setEdits] = createSignal<{
    after: Page<Item>
    patches: ReadonlyMap<string, Partial<Item>>
    removed: ReadonlySet<string>
  } | null>(null)
  const [loadingMore, setLoadingMore] = createSignal(false)
  const [loadMoreError, setLoadMoreError] = createSignal<unknown>(null)

  const pages = createMemo(() => {
    const head = first()
    const extra = more()
    return extra && extra.after === head ? [head, ...extra.pages] : [head]
  })

  const items = createMemo(() => {
    const head = first()
    const edit = edits()
    const current = edit && edit.after === head ? edit : null
    const seen = new Set<string>()
    const result: Item[] = []
    for (const page of pages()) {
      for (const item of page.items) {
        const id = options.id(item)
        if (seen.has(id) || current?.removed.has(id)) continue
        seen.add(id)
        const patch = current?.patches.get(id)
        result.push(patch ? { ...item, ...patch } : item)
      }
    }
    return result
  })

  const hasMore = createMemo(() => Boolean(pages().at(-1)?.nextCursor))
  const refreshing = () => isPending(first)

  let inflight: Promise<void> | null = null

  const loadMore = (): Promise<void> => {
    inflight ??= (async () => {
      // Nothing to continue from while the first page is still on its way.
      const loaded = settled(pages)
      const cursor = loaded?.at(-1)?.nextCursor
      if (!loaded || !cursor) return
      const head = loaded[0]
      setLoadingMore(true)
      setLoadMoreError(null)
      try {
        const next = await options.page(cursor)
        setMore((previous) => ({
          after: head,
          pages: [
            ...(previous && previous.after === head ? previous.pages : []),
            next,
          ],
        }))
      } catch (cause) {
        setLoadMoreError(cause)
      } finally {
        setLoadingMore(false)
      }
    })().finally(() => {
      inflight = null
    })
    return inflight
  }

  const edit = (
    update: (patches: Map<string, Partial<Item>>, removed: Set<string>) => void,
  ) => {
    // An edit applies on top of a loaded first page. While that page is
    // being fetched there is nothing to change, and the page that arrives
    // already reflects whatever the edit announced.
    const head = settled(first)
    if (!head) return
    setEdits((previous) => {
      const current = previous && previous.after === head ? previous : null
      const patches = new Map(current?.patches)
      const removed = new Set(current?.removed)
      update(patches, removed)
      return { after: head, patches, removed }
    })
  }

  const patch = (id: string, changes: Partial<Item>) =>
    edit((patches) => {
      patches.set(id, { ...patches.get(id), ...changes })
    })

  const remove = (id: string) =>
    edit((_patches, removed) => {
      removed.add(id)
    })

  if (options.edits) {
    useChannel(options.edits, (event) => {
      if ("remove" in event) remove(event.id)
      else patch(event.id, event.patch)
    })
  }

  return {
    items,
    hasMore,
    refreshing,
    loadingMore,
    loadMoreError,
    loadMore,
    patch,
    remove,
  }
}
