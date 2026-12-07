import { MEDIA_FILTERS, type MediaFilter } from "@alloy/contracts"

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

/** The URL form of a filter set, with the defaults left out. */
export function toLibrarySearch({
  sort,
  media,
}: {
  sort: LibrarySort
  media: MediaFilter
}): LibrarySearch {
  const search: LibrarySearch = {}
  if (sort !== "recent") search.sort = sort
  if (media !== "all") search.media = media
  return search
}

export function librarySort(search: LibrarySearch): LibrarySort {
  return search.sort ?? "recent"
}

export function libraryMedia(search: LibrarySearch): MediaFilter {
  return search.media ?? "all"
}
