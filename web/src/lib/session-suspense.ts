import type { Accessor } from "solid-js"

import type { PublicAuthConfig } from "@/api/schema.gen"

import { publicConfig, reloadPublicConfig } from "./public-config"
import { currentSession, loadSession, type Session } from "./session"

/**
 * Legacy names for the session and public config, kept so ported screens
 * can keep their imports. Nothing here suspends any more: both values are
 * loaded before the first render (see `main.tsx`), so these are plain
 * reactive accessors. New code imports `@/lib/session` and
 * `@/lib/public-config` directly.
 */

export type { Session }

export function useSuspenseSession(): Accessor<Session | null> {
  return currentSession
}

export function useSuspenseAuthConfig(): Accessor<PublicAuthConfig> {
  return publicConfig
}

export { loadSession }

/** Fetches the public config again (legacy `invalidateAuthConfig`). */
export function invalidateAuthConfig(): void {
  void reloadPublicConfig().catch(() => {
    // The current config stays; the next reload tries again.
  })
}
