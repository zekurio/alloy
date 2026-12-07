import type { ClipFeedSort, ClipRow, FeedFilter } from "@alloy/api"
import { t } from "@alloy/i18n"
import { LoadingState } from "@alloy/ui/components/loading-state"
import { Spinner } from "@alloy/ui/components/spinner"
import { cn } from "@alloy/ui/lib/utils"
import { useMemo } from "react"

import { ClipCardList } from "@/components/clip/clip-card-list"
import { ContentEmptyState } from "@/components/feedback/empty-state"
import { LoadErrorState } from "@/components/routes/load-error"
import { feedFilterId, useFeedInfiniteQuery } from "@/lib/feed-queries"
import { useInfiniteScrollSentinel } from "@/lib/use-infinite-scroll-sentinel"

type FeedSectionProps = {
  filter: FeedFilter
  sort: ClipFeedSort
  viewerId: string | undefined
}

const FEED_PAGE_LIMIT = 20

function emptyTitle(filter: FeedFilter): string {
  if (filter.media === "image") return t("No screenshots yet")
  if (filter.media === "all") return t("No posts yet")
  switch (filter.kind) {
    case "all":
      return t("No public clips yet")
    case "game":
      return t("No clips in this game yet")
  }
}

function emptyHint(filter: FeedFilter): string {
  switch (filter.kind) {
    case "all":
      return t("Be the first to post one.")
    case "game":
      return t("Be the first to post one.")
  }
}

function FeedSentinelStatus({
  isRefreshing,
  isFetchingNextPage,
  hasRows,
  error,
  onRetry,
}: {
  isRefreshing: boolean
  isFetchingNextPage: boolean
  hasRows: boolean
  error: unknown
  onRetry: () => void
}) {
  if ((isFetchingNextPage || isRefreshing) && hasRows) {
    return (
      <span
        className={cn(
          "inline-flex items-center gap-2 text-xs",
          "tracking-wide text-foreground-faint uppercase",
        )}
      >
        <Spinner className="size-3" />
      </span>
    )
  }
  if (error && hasRows) {
    return (
      <div role="alert">
        <span className="sr-only">{t("Couldn't load more clips")}</span>
        <button
          type="button"
          onClick={onRetry}
          className={cn(
            "rounded-md px-2 py-1 text-xs font-medium tracking-wide text-accent uppercase",
            "hover:bg-accent-soft",
            "focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
          )}
        >
          {t("Retry")}
        </button>
      </div>
    )
  }
  return null
}

function FeedSectionBody({
  initialLoad,
  hasData,
  error,
  hasRows,
  rows,
  filter,
  feedId,
  viewerId,
  onRetry,
}: {
  initialLoad: boolean
  hasData: boolean
  error: unknown
  hasRows: boolean
  rows: ClipRow[]
  filter: FeedFilter
  feedId: string
  viewerId: string | undefined
  onRetry: () => void
}) {
  if (initialLoad) {
    return <LoadingState />
  }

  if (!hasData && error) {
    return <LoadErrorState title={t("Couldn't load feed")} onRetry={onRetry} />
  }

  if (!hasRows) {
    return (
      <ContentEmptyState
        seed={`feed-${feedId}-empty`}
        size="lg"
        title={emptyTitle(filter)}
        hint={emptyHint(filter)}
      />
    )
  }

  return (
    <ClipCardList
      rows={rows}
      isOwnedByViewer={(row) => row.authorId === viewerId}
      listKey={`home:feed:${feedId}`}
      hide={filter.kind === "game" ? "game" : undefined}
    />
  )
}

/**
 * True once the feed has loaded and holds no rows. Shares the cache entry
 * with FeedSection, so callers can hide filter chrome over an empty feed.
 */
export function useIsFeedEmpty(filter: FeedFilter, sort: ClipFeedSort) {
  const { data, isPlaceholderData } = useFeedInfiniteQuery(filter, sort, {
    limit: FEED_PAGE_LIMIT,
  })
  return (
    data !== undefined &&
    !isPlaceholderData &&
    data.pages.every((page) => page.items.length === 0)
  )
}

function useFeedSectionState(filter: FeedFilter, sort: ClipFeedSort) {
  const feedId = `${feedFilterId(filter)}:${sort}`
  const {
    data,
    error,
    fetchNextPage,
    hasNextPage,
    isFetching,
    isFetchingNextPage,
    isPlaceholderData,
    isPending,
    refetch,
  } = useFeedInfiniteQuery(filter, sort, { limit: FEED_PAGE_LIMIT })
  const rows = useMemo(
    () => (data ? data.pages.flatMap((page) => page.items) : []),
    [data],
  )
  const hasData = data !== undefined

  const initialLoad = isPending && rows.length === 0
  const hasRows = rows.length > 0
  const isRefreshing =
    hasRows && (isFetching || isPlaceholderData) && !isFetchingNextPage
  const showSentinel =
    hasNextPage !== false ||
    isFetchingNextPage ||
    isRefreshing ||
    (Boolean(error) && hasRows)

  return {
    feedId,
    rows,
    error,
    fetchNextPage,
    hasNextPage,
    isFetchingNextPage,
    isRefreshing,
    initialLoad,
    hasData,
    hasRows,
    refetch,
    showSentinel,
  }
}

export function FeedSection({ filter, sort, viewerId }: FeedSectionProps) {
  const state = useFeedSectionState(filter, sort)

  const sentinelRef = useInfiniteScrollSentinel(
    state.fetchNextPage,
    Boolean(state.hasNextPage),
    state.isFetchingNextPage,
  )

  return (
    <section aria-busy={state.isRefreshing ? true : undefined}>
      <div
        className={cn(
          "transition-opacity duration-150",
          state.isRefreshing && "opacity-70",
        )}
      >
        <FeedSectionBody
          initialLoad={state.initialLoad}
          hasData={state.hasData}
          error={state.error}
          hasRows={state.hasRows}
          rows={state.rows}
          filter={filter}
          feedId={state.feedId}
          viewerId={viewerId}
          onRetry={() => void state.refetch()}
        />
      </div>

      {state.showSentinel ? (
        <div
          ref={sentinelRef}
          className="mt-6 flex min-h-6 items-center justify-center"
        >
          <FeedSentinelStatus
            isRefreshing={state.isRefreshing}
            isFetchingNextPage={state.isFetchingNextPage}
            hasRows={state.hasRows}
            error={state.error}
            onRetry={() => void state.refetch()}
          />
        </div>
      ) : null}
    </section>
  )
}
