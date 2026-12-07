import type { ClipRow } from "@alloy/api"
import type { MediaFilter } from "@alloy/contracts"
import { t } from "@alloy/i18n"
import { AppMainColumn, AppMainScroll } from "@alloy/ui/components/app-shell"
import { Button } from "@alloy/ui/components/button"
import { GameIcon } from "@alloy/ui/components/game-icon"
import { LoadingState } from "@alloy/ui/components/loading-state"
import { PageHeader } from "@alloy/ui/components/page-header"
import { PageToolbar } from "@alloy/ui/components/page-toolbar"
import { Spinner } from "@alloy/ui/components/spinner"
import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate } from "@tanstack/react-router"
import {
  AlertCircleIcon,
  BanIcon,
  CheckIcon,
  LayersIcon,
  SearchXIcon,
  SquareCheckIcon,
} from "lucide-react"
import { useCallback, useMemo, useState } from "react"

import { ClipGrid } from "@/components/clip/clip-grid"
import {
  FilterChipRail,
  type FilterChipOption,
} from "@/components/clip/filter-chip-rail"
import { MediaFilterControl } from "@/components/clip/media-filter-control"
import {
  SortDropdown,
  type SortDropdownOption,
} from "@/components/clip/sort-dropdown"
import { EmptyState } from "@/components/feedback/empty-state"
import { useDeferredSearchQuery } from "@/components/search/app-search"
import { useUploadQueue } from "@/components/upload/upload-flow-context"
import type { QueueItem } from "@/components/upload/upload-queue-types"
import { useSession } from "@/lib/auth-client"
import {
  flattenUserClipPages,
  userClipsInfiniteQueryOptions,
  warmClipDetailCache,
} from "@/lib/clip-queries"
import { type LibrarySort, toLibrarySearch } from "@/lib/library-search"
import { useInfiniteScrollSentinel } from "@/lib/use-infinite-scroll-sentinel"

import { buildLibraryGroups, type LibraryGroupView } from "./library-data"
import { filterLibraryClips, type LibraryVisibility } from "./library-entries"
import { UploadedClipCard } from "./library-entry-cards"
import {
  LibrarySelectionBar,
  SelectableClip,
  useLibrarySelection,
  type LibrarySelection,
} from "./library-selection"
import { LibraryVisibilityFilter } from "./library-visibility-filter"

const LIBRARY_SORT_OPTIONS: ReadonlyArray<SortDropdownOption<LibrarySort>> = [
  { key: "recent", label: t("Newest") },
  { key: "oldest", label: t("Oldest") },
]

export function LibraryPage({
  sort,
  media,
}: {
  sort: LibrarySort
  media: MediaFilter
}) {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const deferredQuery = useDeferredSearchQuery()
  const [groupKey, setGroupKey] = useState<string | null>(null)
  const [visibility, setVisibility] = useState<LibraryVisibility>("any")
  const { queue } = useUploadQueue()
  const model = useLibraryContentModel({
    media,
    visibility,
    query: deferredQuery,
    groupKey,
    sort,
  })
  // The defaults stay out of the URL; the editor gets the same filters so
  // prev/next and "back" mirror this grid.
  const search = toLibrarySearch({ sort, media })
  const warmCloudClip = useCallback(
    (row: ClipRow) => warmClipDetailCache(queryClient, row),
    [queryClient],
  )
  const transferByClipId = useMemo(
    () => new Map(queue.map((item) => [item.id, item])),
    [queue],
  )
  const selection = useLibrarySelection(model.rows)

  return (
    <AppMainColumn className="relative">
      <PageHeader
        title={t("Library")}
        description={t("Everything you've uploaded, public or not")}
      />
      <PageToolbar pinned rail={false}>
        <LibraryToolbar
          groups={model.groups}
          groupKey={groupKey}
          onGroupChange={setGroupKey}
        />
        <div className="flex shrink-0 items-center gap-2">
          <MediaFilterControl
            value={media}
            onChange={(next) => {
              void navigate({
                to: "/library",
                search: toLibrarySearch({ sort, media: next }),
              })
            }}
          />
          <LibraryVisibilityFilter
            value={visibility}
            onChange={setVisibility}
          />
          <Button
            variant={selection.selecting ? "primary" : "secondary"}
            onClick={() =>
              selection.selecting
                ? selection.clear()
                : selection.setPicking(true)
            }
          >
            {selection.selecting ? (
              <CheckIcon className="size-4" />
            ) : (
              <SquareCheckIcon className="size-4" />
            )}
            {selection.selecting ? t("Done") : t("Select")}
          </Button>
          <SortDropdown
            value={sort}
            options={LIBRARY_SORT_OPTIONS}
            renderOptionLink={(opt, active) => (
              <Link
                to="/library"
                search={toLibrarySearch({ sort: opt.key, media })}
                data-active={active ? "true" : undefined}
              />
            )}
          />
        </div>
      </PageToolbar>
      {/* While picking, the scroll end clears the floating action bar so the
          last row's pick boxes stay reachable. */}
      <AppMainScroll className={selection.selecting ? "!pt-0 !pb-24" : "!pt-0"}>
        <section className="flex w-full flex-col gap-6">
          <LibraryBody
            rows={model.rows}
            transferByClipId={transferByClipId}
            loading={model.loading}
            hasAnything={model.hasAnything}
            query={deferredQuery}
            selection={selection}
            onOpen={(row) => {
              warmCloudClip(row)
              void navigate({
                to: "/library/clips/$clipId",
                params: { clipId: row.id },
                search,
              })
            }}
            onIntent={warmCloudClip}
          />
          <LibraryPagingSentinel paging={model.paging} />
        </section>
      </AppMainScroll>
      <LibrarySelectionBar selection={selection} total={model.rows.length} />
    </AppMainColumn>
  )
}

function useLibraryContentModel({
  media,
  visibility,
  query,
  groupKey,
  sort,
}: {
  media: MediaFilter
  visibility: LibraryVisibility
  query: string
  groupKey: string | null
  sort: LibrarySort
}) {
  const { data: session } = useSession()
  const handle = session?.user?.username ?? ""
  const uploadedQuery = useInfiniteQuery(
    userClipsInfiniteQueryOptions(handle, sort),
  )
  const uploaded = useMemo(
    () => flattenUserClipPages(uploadedQuery.data?.pages),
    [uploadedQuery.data],
  )
  const uploadedComplete = !uploadedQuery.hasNextPage

  const groups = useMemo(() => buildLibraryGroups(uploaded), [uploaded])

  const rows = useMemo(() => {
    const active = groupKey
      ? (groups.find((group) => group.key === groupKey) ?? null)
      : null
    return filterLibraryClips(uploaded, { active, media, visibility, query })
  }, [uploaded, groups, groupKey, media, visibility, query])
  const pagingError = uploadedQuery.isFetchNextPageError
  // A filter can hide every loaded clip while older pages may still match;
  // keep loading rather than claiming the library has nothing here.
  const loading =
    (handle.length > 0 && uploadedQuery.isLoading) ||
    (!uploadedComplete && !pagingError)
  const paging: LibraryPaging = {
    pageCount: uploadedQuery.data?.pages.length ?? 0,
    hasNextPage: uploadedQuery.hasNextPage,
    isFetchingNextPage: uploadedQuery.isFetchingNextPage,
    error: pagingError,
    fetchNextPage: async () => {
      await uploadedQuery.fetchNextPage()
    },
  }

  return {
    groups,
    rows,
    loading,
    hasAnything: uploaded.length > 0,
    paging,
  }
}

type LibraryPaging = {
  pageCount: number
  hasNextPage: boolean
  isFetchingNextPage: boolean
  error: boolean
  fetchNextPage: () => Promise<void>
}

function LibraryPagingSentinel({ paging }: { paging: LibraryPaging }) {
  const sentinelRef = useInfiniteScrollSentinel(
    paging.fetchNextPage,
    paging.hasNextPage && !paging.error,
    paging.isFetchingNextPage,
  )
  if (!paging.hasNextPage) return null
  return (
    <div
      // Remount per page so a sentinel still in view after a page lands (a
      // filter can hide most of it) is observed afresh and loads the next.
      key={paging.pageCount}
      ref={sentinelRef}
      className="flex min-h-6 items-center justify-center"
    >
      {paging.isFetchingNextPage ? (
        <Spinner className="size-3" />
      ) : paging.error ? (
        <div
          role="alert"
          className="text-foreground-muted flex items-center gap-2 text-xs"
        >
          <AlertCircleIcon className="text-destructive size-4" />
          <span>{t("Couldn't load more clips")}</span>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => void paging.fetchNextPage()}
          >
            {t("Retry")}
          </Button>
        </div>
      ) : null}
    </div>
  )
}

function LibraryToolbar({
  groups,
  groupKey,
  onGroupChange,
}: {
  groups: LibraryGroupView[]
  groupKey: string | null
  onGroupChange: (groupKey: string | null) => void
}) {
  const ALL_GAMES = "__all"
  const options: FilterChipOption<string>[] = [
    { key: ALL_GAMES, label: t("All games") },
    ...groups.map((group) => ({
      key: group.key,
      label: group.label,
      icon:
        group.kind === "no-game" ? (
          <BanIcon />
        ) : (
          <GameIcon src={group.iconUrl} name={group.label} framed />
        ),
    })),
  ]

  return (
    <FilterChipRail
      options={options}
      activeKey={groupKey ?? ALL_GAMES}
      onSelect={(key) => onGroupChange(key === ALL_GAMES ? null : key)}
    />
  )
}

function LibraryBody({
  rows,
  transferByClipId,
  loading,
  hasAnything,
  query,
  selection,
  onOpen,
  onIntent,
}: {
  rows: ClipRow[]
  transferByClipId: Map<string, QueueItem>
  loading: boolean
  hasAnything: boolean
  query: string
  selection: LibrarySelection
  onOpen: (row: ClipRow) => void
  onIntent: (row: ClipRow) => void
}) {
  if (rows.length === 0) {
    if (loading) {
      return <LoadingState className="py-16" />
    }

    if (!hasAnything) {
      return (
        <EmptyState
          icon={LayersIcon}
          size="lg"
          fill
          title={t("Your library is empty")}
          hint={t("Captures and clips will appear here.")}
        />
      )
    }

    return (
      <EmptyState
        icon={SearchXIcon}
        size="lg"
        fill
        title={t("No captures here")}
        hint={
          query.trim()
            ? t("Try a different search or filter.")
            : t("Pick another game or add a capture.")
        }
      />
    )
  }

  return (
    <ClipGrid>
      {rows.map((row) => (
        <SelectableClip
          key={row.id}
          title={row.title}
          selected={selection.ids.has(row.id)}
          selecting={selection.selecting}
          onToggle={() => selection.toggle(row.id)}
        >
          <UploadedClipCard
            row={row}
            transfer={transferByClipId.get(row.id)}
            onOpen={() => onOpen(row)}
            onIntent={() => onIntent(row)}
          />
        </SelectableClip>
      ))}
    </ClipGrid>
  )
}
