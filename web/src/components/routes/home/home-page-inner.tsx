import { createMemo, Show } from "solid-js"

import { SortDropdown } from "@/components/clip/sort-dropdown"
import { CLIP_SORT_OPTIONS, DEFAULT_CLIP_SORT } from "@/lib/clip-sort"
import { feedFilterId } from "@/lib/feed-queries"
import type { HomeSearch } from "@/lib/home-search"
import { currentUser } from "@/lib/session"
import { AppMainColumn, AppMainScroll } from "@/ui/components/app-shell"
import { PageToolbar } from "@/ui/components/page-toolbar"

import { FeedChipBar, homeSearchHref } from "./feed-chip-bar"
import { FeedSection, useIsFeedEmpty } from "./feed-section"
import { homeFeed } from "./home-feed"

export function HomePageInner(props: {
  screenshots?: boolean
  search: HomeSearch
}) {
  const to = () => (props.screenshots ? "/screenshots" : "/")
  const feed = () =>
    homeFeed(props.search, props.screenshots ? "image" : "video")

  // The search object changes with every query-string change (`?clip=` when
  // the viewer opens); the filter keeps its identity while its contents
  // match, so the list keeps the pages it has loaded.
  const filter = createMemo(() => feed().filter, {
    equals: (a, b) => feedFilterId(a) === feedFilterId(b),
  })
  const sort = createMemo(() => feed().sort)

  const viewerId = () => currentUser()?.id
  // Nothing to narrow or reorder: keep the toolbar only while a game filter
  // is active, so it can still be cleared.
  const feedEmpty = useIsFeedEmpty(filter, sort)
  const showToolbar = () => !feedEmpty() || filter().kind !== "all"

  const toolbar = () => (
    <PageToolbar pinned rail={false}>
      <FeedChipBar filter={filter()} search={props.search} to={to()} />
      <div class="shrink-0">
        <SortDropdown
          value={sort()}
          options={CLIP_SORT_OPTIONS}
          contentClassName="w-40"
          renderOptionLink={(opt, active) => (linkProps) => (
            <a
              {...linkProps}
              href={homeSearchHref(to(), {
                ...props.search,
                // The default sort stays out of the URL.
                sort: opt.key === DEFAULT_CLIP_SORT ? undefined : opt.key,
              })}
              data-active={active ? "true" : undefined}
            />
          )}
        />
      </div>
    </PageToolbar>
  )

  return (
    <AppMainColumn>
      <Show when={showToolbar()}>{toolbar()}</Show>
      <AppMainScroll class={showToolbar() ? "!pt-0" : undefined}>
        <section class="flex w-full flex-col gap-6">
          <FeedSection filter={filter()} sort={sort()} viewerId={viewerId()} />
        </section>
      </AppMainScroll>
    </AppMainColumn>
  )
}
