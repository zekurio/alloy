import type { MediaFilter } from "@/api/schema.gen"
import {
  getFeedChips,
  getFeedPage,
  type ClipFeedSort,
  type FeedFilter,
} from "@/lib/feed-queries"
import {
  homeFeedFilter,
  homeFeedSort,
  parseHomeSearch,
  type HomeSearch,
} from "@/lib/home-search"
import { parseSearch } from "@/lib/route-search"

/** Rows per feed page; the route preload and the page must agree on it. */
export const FEED_PAGE_LIMIT = 20

export interface HomeFeed {
  filter: FeedFilter
  sort: ClipFeedSort
}

/** What the home feed (or `/screenshots`) lists for a search. */
export function homeFeed(search: HomeSearch, media: MediaFilter): HomeFeed {
  return {
    filter: { ...homeFeedFilter(search), media },
    sort: homeFeedSort(search),
  }
}

/**
 * Route preload for `/` and `/screenshots`: starts the chips and the first
 * page with the same arguments the page reads, so the `query` cache hands
 * both over.
 */
export function preloadHomeFeed(locationSearch: string, media: MediaFilter) {
  const { filter, sort } = homeFeed(
    parseHomeSearch(parseSearch(locationSearch)),
    media,
  )
  void getFeedChips(media)
  void getFeedPage(filter, sort, null, FEED_PAGE_LIMIT)
}
