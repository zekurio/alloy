import type { MediaFilter } from "@/api/schema.gen"

import { MEDIA_FILTERS } from "./contracts"

export type LibrarySort = "recent" | "oldest"

export type LibrarySearch = {
  sort?: LibrarySort
  /** The default (every upload) stays out of the URL. */
  media?: Exclude<MediaFilter, "all">
}

export interface LibrarySearchInput {
  sort?: unknown
  media?: unknown
}

export function parseLibrarySearch(search: LibrarySearchInput): LibrarySearch {
  const parsed: LibrarySearch = {}
  // The defaults (newest first, every upload) stay out of the URL.
  if (search.sort === "oldest") parsed.sort = "oldest"
  const media = MEDIA_FILTERS.find((value) => value === search.media)
  if (media && media !== "all") parsed.media = media
  return parsed
}

interface LibraryFilters {
  sort: LibrarySort
  media: MediaFilter
}

/** The URL form of a filter set, with the defaults left out. */
export function toLibrarySearch(filters: LibraryFilters): LibrarySearch {
  const search: LibrarySearch = {}
  if (filters.sort !== "recent") search.sort = filters.sort
  if (filters.media !== "all") search.media = filters.media
  return search
}

export function librarySort(search: LibrarySearch): LibrarySort {
  return search.sort ?? "recent"
}

export function libraryMedia(search: LibrarySearch): MediaFilter {
  return search.media ?? "all"
}
