import { revalidate } from "@solidjs/router"

import { reloadPublicConfig } from "./public-config"

/**
 * The legacy app kept server data in a TanStack QueryClient. Reads now live
 * in the router's `query` cache (see web/README.md, "Talking to the API"),
 * which needs no client object; this module keeps the one app-wide operation
 * that cache needs: dropping everything that belonged to the previous viewer.
 *
 * Freshness without a stale time: a `query` entry is reused while something
 * on screen reads it and for 5 s after the last reader leaves (3 min for
 * back/forward), so coming back to a page refetches it. Writes revalidate
 * the keys they change. There is no global refetch on window focus; a view
 * that wants one uses `useRevalidateOnFocus` from `@/lib/use-polling`.
 */
export function resetClientState(): void {
  // Every cached read becomes stale, and the ones on screen refetch under the
  // new (or no) session.
  revalidate()
  void reloadPublicConfig().catch(() => {
    // The current config stays; the next reload tries again.
  })
}
