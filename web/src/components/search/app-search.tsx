import type { JSX } from "@solidjs/web"
import { createSignal, onSettled, type Accessor } from "solid-js"

const SEARCH_DEBOUNCE_MS = 180

const [query, setQuerySignal] = createSignal("")
/** `query` once it has held still for {@link SEARCH_DEBOUNCE_MS}. */
const [debouncedQuery, setDebouncedQuery] = createSignal("")
const [open, setOpenSignal] = createSignal(false)

let debounceTimer: ReturnType<typeof setTimeout> | undefined

function updateQuery(next: string, nextOpen?: boolean) {
  setQuerySignal(next)
  if (nextOpen !== undefined) setOpenSignal(nextOpen)
  clearTimeout(debounceTimer)
  debounceTimer = setTimeout(() => setDebouncedQuery(next), SEARCH_DEBOUNCE_MS)
}

export interface AppSearchState {
  query: Accessor<string>
  debouncedQuery: Accessor<string>
  open: Accessor<boolean>
  setQuery: (next: string) => void
  clear: () => void
  setOpen: (open: boolean) => void
  reset: () => void
}

const appSearchState: AppSearchState = {
  query,
  debouncedQuery,
  open,
  setQuery: (next) => updateQuery(next, next.length > 0 ? true : undefined),
  clear: () => updateQuery("", false),
  setOpen: (next) => setOpenSignal(next),
  reset: () => {
    clearTimeout(debounceTimer)
    setQuerySignal("")
    setDebouncedQuery("")
    setOpenSignal(false)
  },
}

/** The header search box, shared by the header, its results and the library. */
export function useAppSearchStore(): AppSearchState {
  return appSearchState
}

/** The search query debounced and trimmed for network search. */
export function useDeferredSearchQuery(): Accessor<string> {
  return () => debouncedQuery().trim()
}

/**
 * Scopes the search to an app shell: a shell that mounts again, e.g. after
 * signing out, starts with an empty search box.
 */
export function AppSearchProvider(props: { children?: JSX.Element }) {
  onSettled(() => () => appSearchState.reset())
  return props.children
}
