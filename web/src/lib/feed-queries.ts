import { query } from "@solidjs/router"
import type { Accessor } from "solid-js"

import { api } from "@/api/client"
import type {
  Clip,
  ClipPage,
  FeedChipList,
  MediaFilter,
} from "@/api/schema.gen"

import { clipListEdits } from "./clip-queries"
import { createInfiniteList, type InfiniteList } from "./infinite-list"

/**
 * The home and game feeds, the feed's game chips, and "more like this".
 *
 * | Legacy                                        | New                                          |
 * | --------------------------------------------- | -------------------------------------------- |
 * | `useFeedInfiniteQuery(f, s, { limit })`, `feedInfiniteQueryOptions(...)` | `createFeedList(() => ({ filter, sort, limit }))`; page read `getFeedPage(f, s, cursor, limit)` |
 * | `useFeedChipsQuery(media)`, `feedChipsQueryOptions(media)` | `getFeedChips(media)` (`games` is now `items`) |
 * | `recommendedClipsQueryOptions(clipId, viewerId)` | `getRecommendedClips(clipId, viewerId)`  |
 * | `feedKeys.all` / `lists()` / `chips()` (arrays) | `feedKeys.all` / `.page` / `.chips` (strings) |
 */

/** Which clips a feed lists (legacy `FeedFilter` from contracts). */
export type FeedFilter = { media?: MediaFilter } & (
  | { kind: "all" }
  | { kind: "game"; gameId: string; authorId?: string }
)

export type ClipListSort = "top" | "recent"
export type ClipFeedSort = ClipListSort | "recommended"

/** `query` names of the feed family; `all` is the shared prefix. */
export const feedKeys = {
  all: "feed/",
  page: "feed/page",
  chips: "feed/chips",
  recommended: "feed/recommended",
} as const

const DEFAULT_FEED_LIMIT = 20
const RECOMMENDED_LIMIT = 12

function filterKey(filter: FeedFilter): readonly string[] {
  const media = filter.media ?? "video"
  if (filter.kind !== "game") return [filter.kind, media]
  if (filter.authorId) return ["game", filter.gameId, filter.authorId, media]
  return ["game", filter.gameId, media]
}

/**
 * Stable string identity for a feed filter, so list keys and UI ids (toasts)
 * can never disagree about what distinguishes two filters.
 */
export function feedFilterId(filter: FeedFilter): string {
  return filterKey(filter).join(":")
}

/**
 * One page of a feed: `cursor` is null for the first page. Pass the same
 * arguments from a route `preload` and the page so they share the request.
 */
export const getFeedPage = query(
  (
    filter: FeedFilter,
    sort: ClipFeedSort,
    cursor: string | null,
    limit: number = DEFAULT_FEED_LIMIT,
  ): Promise<ClipPage> =>
    api.listFeed({
      query: {
        filter: filter.kind,
        media: filter.media ?? "video",
        sort,
        gameId: filter.kind === "game" ? filter.gameId : undefined,
        authorId: filter.kind === "game" ? filter.authorId : undefined,
        limit,
        cursor: cursor ?? undefined,
      },
    }),
  feedKeys.page,
)

export interface FeedListInput {
  filter: FeedFilter
  sort: ClipFeedSort
  limit?: number
}

/**
 * A feed as a "load more" list of clips that follows clip edits
 * (`clipListEdits`). A changed filter or sort starts over from page one.
 *
 *   const list = createFeedList(() => ({ filter: props.filter, sort: props.sort }))
 */
export function createFeedList(
  input: Accessor<FeedListInput>,
): InfiniteList<Clip> {
  return createInfiniteList({
    page: (cursor) => {
      const { filter, sort, limit } = input()
      return getFeedPage(filter, sort, cursor, limit ?? DEFAULT_FEED_LIMIT)
    },
    id: (clip) => clip.id,
    edits: clipListEdits,
  })
}

/** The game chips above the feed for a media kind. */
export const getFeedChips = query(
  (media: MediaFilter = "video"): Promise<FeedChipList> =>
    api.listFeedChips({ query: { media } }),
  feedKeys.chips,
)

/**
 * Recommended videos to show beside a clip, excluding it. `viewerId` only
 * separates cache entries per viewer (recommendations depend on who asks).
 */
export const getRecommendedClips = query(
  (clipId: string, viewerId: string | null): Promise<ClipPage> => {
    void viewerId
    return api.listFeed({
      query: {
        filter: "all",
        media: "video",
        sort: "recommended",
        excludeClipId: clipId,
        limit: RECOMMENDED_LIMIT,
      },
    })
  },
  feedKeys.recommended,
)
