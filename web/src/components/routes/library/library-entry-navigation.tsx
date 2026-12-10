import { t } from "@alloy/i18n"
import { useNavigate } from "@solidjs/router"
import {
  createEffect,
  createMemo,
  onSettled,
  Show,
  type Accessor,
} from "solid-js"

import {
  type ClipRow,
  createUserClipsList,
  warmClipDetailCache,
} from "@/lib/clip-queries"
import {
  libraryMedia,
  librarySort,
  type LibrarySearch,
  parseLibrarySearch,
} from "@/lib/library-search"
import { useRouteSearch } from "@/lib/route-search"
import { currentUser } from "@/lib/session"
import { Button } from "@/ui/components/button"
import { ChevronLeftIcon, ChevronRightIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

import { filterLibraryClips } from "./library-entries"

// Set while a navigation leaves on purpose; the router asks its leave
// handlers synchronously inside `navigate`, so the flag only covers that call.
let leavingOnPurpose = false

/**
 * Runs a navigation that skips the unsaved-edits prompt: Cancel, or leaving
 * after a delete (legacy `ignoreBlocker`).
 */
export function leaveEditorWithoutPrompt(go: () => void): void {
  leavingOnPurpose = true
  try {
    go()
  } finally {
    leavingOnPurpose = false
  }
}

/** True inside `leaveEditorWithoutPrompt`, for the editor's leave guard. */
export function isLeavingOnPurpose(): boolean {
  return leavingOnPurpose
}

/**
 * The library grid's filters, carried into the editor routes through the URL
 * so prev/next and "back" mirror the grid the item was opened from.
 */
export function useLibrarySearch(): Accessor<LibrarySearch> {
  return useRouteSearch(parseLibrarySearch)
}

/** A library path with the grid's filters as its query string. */
export function librarySearchHref(path: string, search: LibrarySearch): string {
  const params = new URLSearchParams()
  if (search.sort) params.set("sort", search.sort)
  if (search.media) params.set("media", search.media)
  const query = params.toString()
  return query ? `${path}?${query}` : path
}

/** The editor route of a library clip, keeping the grid's filters. */
export function libraryClipHref(clipId: string, search: LibrarySearch): string {
  return librarySearchHref(
    `/library/clips/${encodeURIComponent(clipId)}`,
    search,
  )
}

/**
 * The clips before and after `clipId` in the grid it was opened from. Reads
 * the library's paged list, so read the result under a `<Loading>`.
 */
export function useLibraryEntryNavigation(clipId: Accessor<string>) {
  const search = useLibrarySearch()
  const media = () => libraryMedia(search())
  const sort = createMemo(() => librarySort(search()))
  // The same paged list as the grid, so the pages it loaded carry over.
  const list = createUserClipsList(() => ({
    username: currentUser()?.username ?? "",
    sort: sort(),
  }))

  // Editor navigation walks the same filtered, ordered list as the grid the
  // clip was opened from, so it never crosses into a hidden media kind.
  const entries = createMemo(() =>
    filterLibraryClips(list.items(), {
      active: null,
      media: media(),
      query: "",
    }),
  )
  const index = createMemo(() =>
    entries().findIndex((row) => row.id === clipId()),
  )
  // Load the next page when the current clip is the last loaded entry (so
  // "next" can reach past it) or isn't loaded yet (opened from a deep link).
  // A current clip that is already loaded but hidden by the grid's filters
  // has no neighbours to reach, so the remaining pages are not walked for it.
  const needsNextPage = createMemo(() => {
    if (!list.hasMore() || list.loadingMore() || list.loadMoreError()) {
      return false
    }
    const at = index()
    if (at >= 0) return at === entries().length - 1
    return !list.items().some((row) => row.id === clipId())
  })
  createEffect(needsNextPage, (needed) => {
    // A first page that is being refetched rejects the call (not ready);
    // the list starts over when it lands and this runs again.
    if (needed) list.loadMore().catch(() => undefined)
  })

  return {
    prevEntry: createMemo<ClipRow | null>(() =>
      index() > 0 ? (entries()[index() - 1] ?? null) : null,
    ),
    nextEntry: createMemo<ClipRow | null>(() => {
      const at = index()
      return at >= 0 && at < entries().length - 1
        ? (entries()[at + 1] ?? null)
        : null
    }),
  }
}

export function useNavigateToLibraryEntry() {
  const navigate = useNavigate()
  const search = useLibrarySearch()
  return (
    row: ClipRow,
    options: {
      replace?: boolean
      /** Skips the unsaved-edits prompt, for leaving after a delete. */
      ignoreBlocker?: boolean
    } = {},
  ) => {
    warmClipDetailCache(row)
    const go = () =>
      navigate(libraryClipHref(row.id, search()), {
        replace: options.replace ?? true,
      })
    if (options.ignoreBlocker) leaveEditorWithoutPrompt(go)
    else go()
  }
}

export function LibraryEntryNavButton(props: {
  side: "left" | "right"
  target: ClipRow | null
}) {
  const navigateToEntry = useNavigateToLibraryEntry()
  const label = () =>
    props.side === "left" ? t("Previous library item") : t("Next library item")
  return (
    <Show when={props.target}>
      {(target) => (
        <Button
          variant="ghost"
          size="icon"
          aria-label={label()}
          title={label()}
          class={cn(
            "absolute top-1/2 z-40 h-12 w-12 -translate-y-1/2 rounded-none border-transparent bg-transparent text-white/70 shadow-none drop-shadow-[0_1px_4px_rgba(0,0,0,0.95)] hover:border-transparent hover:bg-transparent hover:text-white hover:shadow-none hover:drop-shadow-[0_1px_4px_rgba(0,0,0,0.95)] [&_svg]:!size-8 [&_svg]:stroke-[2.5]",
            props.side === "left" ? "left-2" : "right-2",
          )}
          onClick={() => navigateToEntry(target())}
        >
          {props.side === "left" ? <ChevronLeftIcon /> : <ChevronRightIcon />}
        </Button>
      )}
    </Show>
  )
}

export function useLibraryEditorShortcuts(options: {
  prevEntry: Accessor<ClipRow | null>
  nextEntry: Accessor<ClipRow | null>
  /**
   * Leaving shortcuts are ignored while true, so a stray key doesn't open the
   * unsaved-edits prompt.
   */
  hasUnsavedEdits: Accessor<boolean>
  onDelete: () => void
  togglePlayback: () => void
}) {
  const navigateToEntry = useNavigateToLibraryEntry()

  onSettled(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (isEditableTarget(event)) return
      if (event.key === " ") {
        event.preventDefault()
        options.togglePlayback()
        return
      }
      if (options.hasUnsavedEdits()) return
      const prevEntry = options.prevEntry()
      const nextEntry = options.nextEntry()
      if (event.key === "ArrowLeft" && prevEntry) {
        event.preventDefault()
        navigateToEntry(prevEntry)
      } else if (event.key === "ArrowRight" && nextEntry) {
        event.preventDefault()
        navigateToEntry(nextEntry)
      } else if (event.key === "Delete") {
        event.preventDefault()
        options.onDelete()
      }
    }
    window.addEventListener("keydown", onKeyDown)
    return () => window.removeEventListener("keydown", onKeyDown)
  })
}

function isEditableTarget(event: KeyboardEvent): boolean {
  const target = event.target instanceof HTMLElement ? event.target : null
  return Boolean(
    target &&
    (target.tagName === "INPUT" ||
      target.tagName === "TEXTAREA" ||
      target.tagName === "BUTTON" ||
      target.isContentEditable ||
      target.closest('[role="slider"]') ||
      target.closest('[role="dialog"]')),
  )
}
