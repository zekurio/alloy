import { query } from "@solidjs/router"

import { api } from "@/api/client"
import type { SearchResults, UserListItem } from "@/api/schema.gen"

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
  "search/results",
)

export type UserListRow = UserListItem
export type { SearchResults }
