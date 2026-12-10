import { sanitizeTag } from "@/lib/clip-fields"
import { parseSearch } from "@/lib/route-search"
import { getTagClipsPage, getTagSummary } from "@/lib/tag-queries"
import { parseTagSearch, tagFilters, type TagSearch } from "@/lib/tag-search"

/** `/tags/<tag>` with `search` in its query string; defaults stay out. */
export function tagPageHref(tag: string, search: TagSearch): string {
  const params = new URLSearchParams()
  if (search.sort) params.set("sort", search.sort)
  if (search.game) params.set("game", search.game)
  const query = params.toString()
  const path = `/tags/${encodeURIComponent(tag)}`
  return query ? `${path}?${query}` : path
}

/**
 * Route preload for `/tags/:tag`: the summary and the first page of clips,
 * with the arguments the page reads.
 */
export function preloadTagPage(
  rawTag: string | undefined,
  locationSearch: string,
): void {
  if (!rawTag) return
  const tag = sanitizeTag(rawTag)
  const filters = tagFilters(parseTagSearch(parseSearch(locationSearch)))
  getTagSummary(tag).catch(() => {
    // The page reads it again and shows the failure.
  })
  getTagClipsPage(tag, filters, null).catch(() => {
    // The page reads it again and shows the failure.
  })
}
