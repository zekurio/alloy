import { query, revalidate } from "@solidjs/router"

import { api } from "@/api/client"
import type {
  CatalogGameSearchResult,
  GameCreatorList,
  GameListItem,
  GameRef,
  MediaFilter,
} from "@/api/schema.gen"

/**
 * Games: the catalogue grid, one game's page, its creators, and the game
 * pickers (SteamGridDB search, local search, name lookup).
 */

/** `query` names of the game family; `all` is the shared prefix. */
const gameKeys = {
  all: "games/",
  search: "games/catalog-search",
  localSearch: "games/local-search",
  list: "games/list",
  detail: "games/detail",
  creators: "games/creators",
} as const

// The server's maximum page size for `GET /games`.
const GAMES_PAGE_LIMIT = 100

/**
 * SteamGridDB autocomplete. A blank query resolves to no results without a
 * request. Debounce `q` before reading.
 */
export const searchGames = query(
  async (q: string): Promise<CatalogGameSearchResult[]> => {
    const trimmed = q.trim()
    if (!trimmed) return []
    const result = await api.searchGameCatalog({ query: { q: trimmed } })
    return result.items
  },
  gameKeys.search,
)

/** Search the local catalogue; blank resolves to no games, no request. */
export const searchLocalGames = query(async (q: string): Promise<GameRef[]> => {
  const trimmed = q.trim()
  if (!trimmed) return []
  const result = await api.searchGames({ query: { q: trimmed } })
  return result.items
}, gameKeys.localSearch)

/** Gets or creates the catalogue row for a SteamGridDB game. */
export function resolveGame(steamgriddbId: number): Promise<GameRef> {
  return api.resolveGame({ body: { steamgriddbId } })
}

/**
 * Every game that has clips, for the `/games` grid. v1 pages this list; the
 * grid shows it whole, so all pages are fetched (one request for up to 100).
 */
export const getGamesList = query(async (): Promise<GameListItem[]> => {
  const games: GameListItem[] = []
  let cursor: string | undefined
  do {
    const page = await api.listGames({
      query: { media: "all", limit: GAMES_PAGE_LIMIT, cursor },
    })
    games.push(...page.items)
    cursor = page.nextCursor ?? undefined
  } while (cursor)
  return games
}, gameKeys.list)

/** Refetches every game read (after an upload or a clip's game changed). */
export function invalidateGameQueries(): void {
  revalidate(gameKeys.all)
}

/** One game with its clip count across all media. 404 rejects. */
export const getGame = query(
  (slug: string): Promise<GameListItem> =>
    api.getGame({ path: { slug }, query: { media: "all" } }),
  gameKeys.detail,
)

/** The top creators chip rail on a game page. */
export const getGameCreators = query(
  (slug: string, media: MediaFilter = "all"): Promise<GameCreatorList> =>
    api.listGameCreators({ path: { slug }, query: { media } }),
  gameKeys.creators,
)

export type { GameListItem }
