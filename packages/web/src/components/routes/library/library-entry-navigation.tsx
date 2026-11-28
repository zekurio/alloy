import type { ClipRow } from "@alloy/api"
import { t } from "@alloy/i18n"
import { Button } from "@alloy/ui/components/button"
import { cn } from "@alloy/ui/lib/utils"
import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate, useSearch } from "@tanstack/react-router"
import { ChevronLeftIcon, ChevronRightIcon } from "lucide-react"
import { useCallback, useEffect, useEffectEvent, useMemo } from "react"

import { useSession } from "@/lib/auth-client"
import {
  flattenUserClipPages,
  userClipsInfiniteQueryOptions,
  warmClipDetailCache,
} from "@/lib/clip-queries"
import {
  libraryMedia,
  librarySort,
  type LibrarySearch,
  parseLibrarySearch,
} from "@/lib/library-search"

import { filterLibraryClips } from "./library-entries"

/**
 * The library grid's filters, carried into the editor routes through the URL
 * so prev/next and "back" mirror the grid the item was opened from.
 */
export function useLibrarySearch(): LibrarySearch {
  const search = useSearch({ strict: false })
  return useMemo(() => parseLibrarySearch(search), [search])
}

/** The clips before and after `clipId` in the grid it was opened from. */
export function useLibraryEntryNavigation(clipId: string) {
  const { data: session } = useSession()
  const search = useLibrarySearch()
  const media = libraryMedia(search)
  const sort = librarySort(search)
  // The same paged list as the grid, so the pages it loaded carry over.
  const uploadedQuery = useInfiniteQuery(
    userClipsInfiniteQueryOptions(session?.user?.username ?? "", sort),
  )
  const uploaded = useMemo(
    () => flattenUserClipPages(uploadedQuery.data?.pages),
    [uploadedQuery.data],
  )

  // Editor navigation walks the same filtered, ordered list as the grid the
  // clip was opened from, so it never crosses into a hidden media kind.
  const entries = useMemo(
    () => filterLibraryClips(uploaded, { active: null, media, query: "" }),
    [uploaded, media],
  )
  const index = entries.findIndex((row) => row.id === clipId)
  // A current clip that is already loaded but hidden by the grid's filters
  // has no neighbours to reach, so the remaining pages are not walked for it.
  const currentLoaded = uploaded.some((row) => row.id === clipId)
  // Load the next page when the current clip is the last loaded entry (so
  // "next" can reach past it) or isn't loaded yet (opened from a deep link).
  const {
    fetchNextPage,
    hasNextPage,
    isFetchingNextPage,
    isFetchNextPageError,
  } = uploadedQuery
  const needsNextPage =
    hasNextPage &&
    !isFetchingNextPage &&
    !isFetchNextPageError &&
    (index < 0 ? !currentLoaded : index === entries.length - 1)
  useEffect(() => {
    if (needsNextPage) void fetchNextPage()
  }, [needsNextPage, fetchNextPage])

  return {
    prevEntry: index > 0 ? entries[index - 1] : null,
    nextEntry:
      index >= 0 && index < entries.length - 1 ? entries[index + 1] : null,
  }
}

export function useNavigateToLibraryEntry() {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const search = useLibrarySearch()
  return useCallback(
    (
      row: ClipRow,
      {
        replace = true,
        ignoreBlocker = false,
      }: {
        replace?: boolean
        /** Skips the unsaved-edits prompt, for leaving after a delete. */
        ignoreBlocker?: boolean
      } = {},
    ) => {
      warmClipDetailCache(queryClient, row)
      void navigate({
        to: "/library/clips/$clipId",
        params: { clipId: row.id },
        search,
        replace,
        ignoreBlocker,
      })
    },
    [navigate, queryClient, search],
  )
}

export function LibraryEntryNavButton({
  side,
  target,
}: {
  side: "left" | "right"
  target: ClipRow | null
}) {
  const navigateToEntry = useNavigateToLibraryEntry()
  if (!target) return null
  return (
    <Button
      variant="ghost"
      size="icon"
      aria-label={
        side === "left" ? t("Previous library item") : t("Next library item")
      }
      title={
        side === "left" ? t("Previous library item") : t("Next library item")
      }
      className={cn(
        "absolute top-1/2 z-40 h-12 w-12 -translate-y-1/2 rounded-none border-transparent bg-transparent text-white/70 shadow-none drop-shadow-[0_1px_4px_rgba(0,0,0,0.95)] hover:border-transparent hover:bg-transparent hover:text-white hover:shadow-none hover:drop-shadow-[0_1px_4px_rgba(0,0,0,0.95)] [&_svg]:!size-8 [&_svg]:stroke-[2.5]",
        side === "left" ? "left-2" : "right-2",
      )}
      onClick={() => navigateToEntry(target)}
    >
      {side === "left" ? <ChevronLeftIcon /> : <ChevronRightIcon />}
    </Button>
  )
}

export function useLibraryEditorShortcuts({
  prevEntry,
  nextEntry,
  hasUnsavedEdits,
  onDelete,
  togglePlayback,
}: {
  prevEntry: ClipRow | null
  nextEntry: ClipRow | null
  /**
   * Leaving shortcuts are ignored while true, so a stray key doesn't open the
   * unsaved-edits prompt.
   */
  hasUnsavedEdits: boolean
  onDelete: () => void
  togglePlayback: () => void
}) {
  const navigateToEntry = useNavigateToLibraryEntry()
  const deleteEntry = useEffectEvent(onDelete)
  const toggleEntryPlayback = useEffectEvent(togglePlayback)

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (isEditableTarget(event)) return
      if (event.key === " ") {
        event.preventDefault()
        toggleEntryPlayback()
        return
      }
      if (hasUnsavedEdits) return
      if (event.key === "ArrowLeft" && prevEntry) {
        event.preventDefault()
        navigateToEntry(prevEntry)
      } else if (event.key === "ArrowRight" && nextEntry) {
        event.preventDefault()
        navigateToEntry(nextEntry)
      } else if (event.key === "Delete") {
        event.preventDefault()
        deleteEntry()
      }
    }
    window.addEventListener("keydown", onKeyDown)
    return () => window.removeEventListener("keydown", onKeyDown)
  }, [hasUnsavedEdits, navigateToEntry, nextEntry, prevEntry])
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
