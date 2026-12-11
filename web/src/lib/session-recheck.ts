import { api, onUnauthorized } from "@/api/client"

import { clientLogger } from "./client-log"
import { currentSession, setSession } from "./session"

type SessionEndedHandler = () => void

let onSessionEnded: SessionEndedHandler | null = null
let pendingRecheck: Promise<void> | null = null

/** Set what runs once the server no longer recognizes this client's session. */
export function setSessionEndedHandler(handler: SessionEndedHandler): void {
  onSessionEnded = handler
}

/**
 * Ask the server whether this client is still signed in. The session loads
 * once at boot, so without this a session that was signed out from another
 * device, or that expired, stays signed in here until a reload, with every
 * request failing. Concurrent callers share one request; a failed re-check
 * keeps the current state.
 */
export function recheckSession(): Promise<void> {
  if (!currentSession()) return Promise.resolve()
  pendingRecheck ??= api
    .getSession()
    .then((fresh) => {
      if (fresh) {
        setSession(fresh)
        return
      }
      // Clearing the session re-runs the route guards, which send protected
      // pages to /login; the handler resets the rest of the client state.
      onSessionEnded?.()
      setSession(null)
    })
    .catch((cause: unknown) => {
      clientLogger.warn("[auth] Failed to re-check session.", cause)
    })
    .finally(() => {
      pendingRecheck = null
    })
  return pendingRecheck
}

/**
 * A `401` while signed in usually means the session ended elsewhere: every
 * API call reports it here (see `onUnauthorized` in `@/api/client`).
 */
export function installSessionRecheck(): void {
  onUnauthorized(() => {
    // The 401 can surface inside a `query` read by an async memo; re-checking
    // in a microtask keeps the session read out of that computation.
    queueMicrotask(() => void recheckSession())
  })
}
