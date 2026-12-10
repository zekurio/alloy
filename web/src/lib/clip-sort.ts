import { t } from "@alloy/i18n"

import { searchEnum } from "./route-search"

const CLIP_SORT_KEYS = ["top", "recent", "recommended"] as const

/** The feed sort values `listFeed` accepts. */
type ClipFeedSort = (typeof CLIP_SORT_KEYS)[number]

/** Feed default: newest first. Ranked feeds are opt-in. */
export const DEFAULT_CLIP_SORT: ClipFeedSort = "recent"

export const CLIP_SORT_OPTIONS: ReadonlyArray<{
  key: ClipFeedSort
  label: string
}> = [
  { key: "recent", label: t("Newest") },
  { key: "recommended", label: t("Recommended") },
  { key: "top", label: t("Top") },
]

export function parseClipSort(cause: unknown): ClipFeedSort | undefined {
  return searchEnum(cause, CLIP_SORT_KEYS)
}
