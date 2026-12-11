import { revalidate } from "@solidjs/router"

import { reloadPublicConfig } from "./public-config"

/**
 * Reads live in the router's `query` cache (see web/README.md, "Talking to
 * the API"). This is the one app-wide operation that cache needs: dropping
 * everything that belonged to the previous viewer.
 *
 * Freshness without a stale time: a `query` entry is reused while something
 * on screen reads it and for 5 s after the last reader leaves (3 min for
 * back/forward), so coming back to a page refetches it. Writes revalidate
 * the keys they change. Nothing refetches on window focus.
 */
export function resetClientState(): void {
  // Every cached read becomes stale, and the ones on screen refetch under the
  // new (or no) session.
  revalidate()
  void reloadPublicConfig().catch(() => {
    // The current config stays; the next reload tries again.
  })
}
