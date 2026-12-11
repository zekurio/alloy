import type { PublicAuthConfig } from "@/api/schema.gen"

import { currentSession, type Session } from "./session"

/**
 * Whether the session's user is an admin. Without an argument it reads the
 * current session, so `isAdmin()` in JSX or a memo is reactive.
 */
export function isAdmin(session: Session | null = currentSession()): boolean {
  return session?.user.role === "admin"
}

/** Whether the first SSO sign-in of an unlinked identity creates an account. */
export function canOidcSignUp(config: PublicAuthConfig): boolean {
  return config.oidc?.allowSignUp === true
}

/** Whether any sign-up method is open: passkeys or SSO. */
export function canSignUp(config: PublicAuthConfig): boolean {
  return (
    (config.openRegistrations && config.passkeyEnabled) || canOidcSignUp(config)
  )
}
