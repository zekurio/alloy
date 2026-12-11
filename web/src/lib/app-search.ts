import { searchFlag, searchString } from "./route-search"

/** Search params every `(app)` page understands (read by `_app.tsx`). */
export interface AppSearch {
  /** Open this clip in the viewer dialog over the page. */
  clip?: string
  /** Open the profile setup prompt, set after sign-up. */
  welcome?: true
}

interface AppSearchInput {
  clip?: unknown
  welcome?: unknown
}

export function parseAppSearch(search: AppSearchInput): AppSearch {
  const clip = searchString(search.clip)
  const parsed: AppSearch = {}
  if (clip) parsed.clip = clip
  if (searchFlag(search.welcome)) {
    parsed.welcome = true
  }
  return parsed
}
