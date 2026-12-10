import { t, tp } from "@alloy/i18n"
import { createMemo, Errored, Loading, Match, Show, Switch } from "solid-js"

import type { GameListItem } from "@/api/schema.gen"
import { ClipCardList } from "@/components/clip/clip-card-list"
import {
  SortDropdown,
  type SortDropdownOption,
} from "@/components/clip/sort-dropdown"
import { EmptyState } from "@/components/feedback/empty-state"
import { GameFilterRail } from "@/components/routes/game-filter-rail"
import { LoadErrorState } from "@/components/routes/load-error"
import { sanitizeTag } from "@/lib/clip-fields"
import { formatCount } from "@/lib/number-format"
import { useRouteSearch } from "@/lib/route-search"
import { currentUser } from "@/lib/session"
import {
  createTagClipsList,
  getTagSummary,
  type TagClipsFilters,
} from "@/lib/tag-queries"
import { parseTagSearch, tagFilters, type TagSearch } from "@/lib/tag-search"
import { useInfiniteScrollSentinel } from "@/lib/use-infinite-scroll-sentinel"
import { AppMain } from "@/ui/components/app-shell"
import { Button } from "@/ui/components/button"
import { LoadingState } from "@/ui/components/loading-state"
import { PageToolbar } from "@/ui/components/page-toolbar"
import { Spinner } from "@/ui/components/spinner"
import { AlertCircleIcon, HashIcon, TagIcon } from "@/ui/icons"

import { tagPageHref } from "./tag-page-search"

const SORTS: ReadonlyArray<SortDropdownOption<"top" | "recent">> = [
  { key: "top", label: t("Top") },
  { key: "recent", label: t("Recent") },
]

export function TagsPageInner(props: { tag: string }) {
  const viewerId = () => currentUser()?.id
  const search = useRouteSearch(parseTagSearch)
  const tag = () => sanitizeTag(props.tag)
  // The search changes with every query-string change (`?clip=` when the
  // viewer opens); the filters keep their identity while their values
  // match, so the list keeps the pages it has loaded.
  const filters = createMemo(() => tagFilters(search()), {
    equals: (a, b) => a.sort === b.sort && a.gameId === b.gameId,
  })
  // A failed summary only costs the header count and the game rail.
  const summary = createMemo(() =>
    getTagSummary(tag()).catch(() => ({ clipCount: null, items: [] })),
  )

  return (
    <AppMain>
      <div class="flex w-full flex-col">
        <Loading
          fallback={
            <>
              <TagHeader tag={tag()} clipCount={undefined} />
              <PageToolbar rail={false}>
                <TagFilterBar tag={tag()} search={search()} games={[]} />
              </PageToolbar>
            </>
          }
        >
          <TagHeader tag={tag()} clipCount={summary().clipCount} />
          <PageToolbar rail={false}>
            <TagFilterBar
              tag={tag()}
              search={search()}
              games={summary().items}
            />
          </PageToolbar>
        </Loading>

        <TagClipsSection
          tag={tag()}
          filters={filters()}
          viewerId={viewerId()}
        />
      </div>
    </AppMain>
  )
}

function clipCountLabel(count: number) {
  return t("{count} {label}", {
    count: formatCount(count),
    label: tp(count, "clip", "clips"),
  })
}

function TagHeader(props: {
  tag: string
  /** `undefined` while loading; `null` when it could not be loaded. */
  clipCount: number | null | undefined
}) {
  return (
    <header class="mb-1 flex min-w-0 items-center gap-3 py-2 sm:gap-4 sm:py-3">
      <span class="border-border bg-surface-raised text-foreground-muted grid size-10 shrink-0 place-items-center rounded-lg border sm:size-12">
        <HashIcon class="size-5 sm:size-6" />
      </span>
      <div class="min-w-0">
        <h1 class="text-foreground text-xl leading-tight font-semibold tracking-[-0.02em] [overflow-wrap:anywhere] sm:text-2xl">
          {props.tag}
        </h1>
        <Switch>
          <Match when={props.clipCount === undefined}>
            <span
              aria-hidden="true"
              class="bg-surface-raised mt-1 block h-4 w-16 animate-pulse rounded"
            />
          </Match>
          <Match when={props.clipCount}>
            {(count) => (
              <p class="text-foreground-muted mt-0.5 text-sm font-medium tabular-nums">
                {clipCountLabel(count())}
              </p>
            )}
          </Match>
          <Match when={props.clipCount === 0}>
            <p class="text-foreground-muted mt-0.5 text-sm font-medium tabular-nums">
              {clipCountLabel(0)}
            </p>
          </Match>
        </Switch>
      </div>
    </header>
  )
}

function TagFilterBar(props: {
  tag: string
  search: TagSearch
  games: readonly GameListItem[]
}) {
  const filters = () => tagFilters(props.search)

  return (
    <>
      <Show when={props.games.length > 0}>
        <GameFilterRail
          games={props.games}
          gameKey={(game) => game.id}
          activeGame={filters().gameId ?? null}
          renderLink={(game) => (linkProps) => (
            <a
              {...linkProps}
              href={tagPageHref(props.tag, { ...props.search, game })}
            />
          )}
        />
      </Show>

      <div class="shrink-0">
        <SortDropdown
          value={filters().sort}
          options={SORTS}
          contentClassName="w-40"
          renderOptionLink={(opt, active) => (linkProps) => (
            <a
              {...linkProps}
              href={tagPageHref(props.tag, {
                ...props.search,
                sort: opt.key === "top" ? undefined : opt.key,
              })}
              data-active={active ? "true" : undefined}
            />
          )}
        />
      </div>
    </>
  )
}

type TagClipsSectionProps = {
  tag: string
  filters: TagClipsFilters
  viewerId: string | undefined
}

/** The `<Errored>` fallback; kept outside the component so it isn't remade. */
function clipsLoadError(_error: () => unknown, reset: () => void) {
  return (
    <LoadErrorState title={t("Couldn't load clips")} onRetry={() => reset()} />
  )
}

function TagClipsSection(props: TagClipsSectionProps) {
  return (
    <Errored fallback={clipsLoadError}>
      <Loading fallback={<LoadingState />}>
        <TagClipsList
          tag={props.tag}
          filters={props.filters}
          viewerId={props.viewerId}
        />
      </Loading>
    </Errored>
  )
}

function TagClipsList(props: TagClipsSectionProps) {
  const list = createTagClipsList(() => ({
    tag: props.tag,
    filters: props.filters,
  }))
  const paginationError = () =>
    Boolean(list.loadMoreError()) && list.items().length > 0

  const sentinel = useInfiniteScrollSentinel(
    list.loadMore,
    () => list.hasMore() && !paginationError(),
    list.loadingMore,
  )

  return (
    <Show
      when={list.items().length > 0}
      fallback={
        <EmptyState
          icon={TagIcon}
          size="lg"
          title={t("No clips tagged #{tag}", { tag: props.tag })}
          hint={
            props.filters.gameId
              ? t("Try a different game or clear the filter.")
              : t("Try a different hashtag.")
          }
        />
      }
    >
      <section
        aria-busy={list.refreshing() ? "true" : undefined}
        class={list.refreshing() ? "opacity-70 transition-opacity" : undefined}
      >
        <ClipCardList
          rows={list.items()}
          isOwnedByViewer={(row) => row.authorId === props.viewerId}
          listKey={`tag:${props.tag}`}
          more={list}
        />
        <Show when={list.hasMore() || list.loadingMore() || paginationError()}>
          <div
            ref={sentinel}
            class="mt-6 flex min-h-6 items-center justify-center"
          >
            <Switch>
              <Match when={list.loadingMore()}>
                <Spinner class="size-3" />
              </Match>
              <Match when={paginationError()}>
                <div
                  role="alert"
                  class="text-foreground-muted flex items-center gap-2 text-xs"
                >
                  <AlertCircleIcon class="text-destructive size-4" />
                  <span>{t("Couldn't load more clips")}</span>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    onClick={() => void list.loadMore()}
                  >
                    {t("Retry")}
                  </Button>
                </div>
              </Match>
            </Switch>
          </div>
        </Show>
      </section>
    </Show>
  )
}
