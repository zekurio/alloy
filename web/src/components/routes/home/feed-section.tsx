import { t } from "@alloy/i18n"
import {
  createDeferred,
  Errored,
  Loading,
  Match,
  Show,
  Switch,
  type Accessor,
} from "solid-js"

import { ClipCardList } from "@/components/clip/clip-card-list"
import { ContentEmptyState } from "@/components/feedback/empty-state"
import { LoadErrorState } from "@/components/routes/load-error"
import {
  createFeedList,
  feedFilterId,
  getFeedPage,
  type ClipFeedSort,
  type FeedFilter,
} from "@/lib/feed-queries"
import { useInfiniteScrollSentinel } from "@/lib/use-infinite-scroll-sentinel"
import { LoadingState } from "@/ui/components/loading-state"
import { Spinner } from "@/ui/components/spinner"
import { cn } from "@/ui/lib/utils"

import { FEED_PAGE_LIMIT } from "./home-feed"

type FeedSectionProps = {
  filter: FeedFilter
  sort: ClipFeedSort
  viewerId: string | undefined
}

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

function FeedSentinelStatus(props: {
  isRefreshing: boolean
  isFetchingNextPage: boolean
  hasRows: boolean
  error: unknown
  onRetry: () => void
}) {
  return (
    <Switch>
      <Match
        when={(props.isFetchingNextPage || props.isRefreshing) && props.hasRows}
      >
        <span
          class={cn(
            "inline-flex items-center gap-2 text-xs",
            "tracking-wide text-foreground-faint uppercase",
          )}
        >
          <Spinner class="size-3" />
        </span>
      </Match>
      <Match when={Boolean(props.error) && props.hasRows}>
        <div role="alert">
          <span class="sr-only">{t("Couldn't load more clips")}</span>
          <button
            type="button"
            onClick={() => props.onRetry()}
            class={cn(
              "rounded-md px-2 py-1 text-xs font-medium tracking-wide text-accent uppercase",
              "hover:bg-accent-soft",
              "focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
            )}
          >
            {t("Retry")}
          </button>
        </div>
      </Match>
    </Switch>
  )
}

/**
 * True once the feed has loaded and holds no rows. Reads the same `query` as
 * FeedSection, so callers can hide filter chrome over an empty feed. Never
 * suspends: false while the first page loads or when it failed (the feed
 * shows the error).
 */
export function useIsFeedEmpty(
  filter: Accessor<FeedFilter>,
  sort: Accessor<ClipFeedSort>,
): Accessor<boolean> {
  return createDeferred(
    async () => {
      try {
        const page = await getFeedPage(filter(), sort(), null, FEED_PAGE_LIMIT)
        return page.items.length === 0
      } catch {
        return false
      }
    },
    { loadingValue: false },
  )
}

function FeedSectionBody(props: FeedSectionProps) {
  const feedId = () => `${feedFilterId(props.filter)}:${props.sort}`
  const list = createFeedList(() => ({
    filter: props.filter,
    sort: props.sort,
    limit: FEED_PAGE_LIMIT,
  }))
  const sentinel = useInfiniteScrollSentinel(
    list.loadMore,
    list.hasMore,
    list.loadingMore,
  )

  const hasRows = () => list.items().length > 0
  const isRefreshing = () => hasRows() && list.refreshing()
  const showSentinel = () =>
    list.hasMore() ||
    list.loadingMore() ||
    isRefreshing() ||
    (Boolean(list.loadMoreError()) && hasRows())

  return (
    <section aria-busy={isRefreshing() ? "true" : undefined}>
      <div
        class={cn(
          "transition-opacity duration-150",
          isRefreshing() && "opacity-70",
        )}
      >
        <Show
          when={hasRows()}
          fallback={
            <ContentEmptyState
              seed={`feed-${feedId()}-empty`}
              size="lg"
              title={emptyTitle(props.filter)}
              hint={emptyHint(props.filter)}
            />
          }
        >
          <ClipCardList
            rows={list.items()}
            isOwnedByViewer={(row) => row.authorId === props.viewerId}
            listKey={`home:feed:${feedId()}`}
            hide={props.filter.kind === "game" ? "game" : undefined}
            more={list}
          />
        </Show>
      </div>

      <Show when={showSentinel()}>
        <div
          ref={sentinel}
          class="mt-6 flex min-h-6 items-center justify-center"
        >
          <FeedSentinelStatus
            isRefreshing={isRefreshing()}
            isFetchingNextPage={list.loadingMore()}
            hasRows={hasRows()}
            error={list.loadMoreError()}
            onRetry={() => void list.loadMore()}
          />
        </div>
      </Show>
    </section>
  )
}

function feedLoadError(_error: unknown, reset: () => void) {
  return (
    <section>
      <LoadErrorState title={t("Couldn't load feed")} onRetry={reset} />
    </section>
  )
}

export function FeedSection(props: FeedSectionProps) {
  return (
    <Errored fallback={feedLoadError}>
      <Loading
        fallback={
          <section>
            <LoadingState />
          </section>
        }
      >
        <FeedSectionBody
          filter={props.filter}
          sort={props.sort}
          viewerId={props.viewerId}
        />
      </Loading>
    </Errored>
  )
}
