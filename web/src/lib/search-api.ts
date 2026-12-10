import { query } from "@solidjs/router"

import { api } from "@/api/client"
import type { SearchResults, UserListItem } from "@/api/schema.gen"

/**
 * The global search popover's read.
 *
 * | Legacy                                   | New                                   |
 * | ---------------------------------------- | ------------------------------------- |
 * | `useSearchQuery(q, { enabled, limit })`  | `getSearchResults(q, limit)`          |
 * | `searchKeys.all` (array)                 | `searchKeys.all` (string)             |
 * | `UserListRow`                            | `UserListRow` (= v1 `UserListItem`)   |
 */

/** `query` names of the search family; `all` is the shared prefix. */
export const searchKeys = {
  all: "search/",
  results: "search/results",
} as const

const EMPTY_RESULTS: SearchResults = { clips: [], games: [], users: [] }

/**
 * Clips, games and users matching `q`. A blank query resolves to empty
 * results without a request. Debounce `q` before reading.
 */
export const getSearchResults = query(
  async (q: string, limit = 8): Promise<SearchResults> => {
    const trimmed = q.trim()
    if (!trimmed) return EMPTY_RESULTS
    return api.search({ query: { q: trimmed, limit } })
  },
  searchKeys.results,
)

export type UserListRow = UserListItem
export type { SearchResults }
