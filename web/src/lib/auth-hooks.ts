import { useNavigate } from "@solidjs/router"
import { createEffect, createMemo, type Accessor } from "solid-js"

import { isAdmin } from "./auth-access"
import { publicConfig } from "./public-config"
import { currentSession, type Session } from "./session"

/** Reactive admin flag. */
export function useIsAdmin(): Accessor<boolean> {
  return () => isAdmin()
}

/**
 * The session, for UI that must leave once it ends but sits outside a
 * guarded route: the settings dialog opens over unguarded pages too, so a
 * session that ends while it is open has no route guard to move it on.
 * Returns null (and navigates away) while there is no session.
 */
export function useRequireAuthStrict(): Accessor<Session | null> {
  const navigate = useNavigate()
  const target = createMemo(() =>
    publicConfig().setupRequired
      ? "/setup"
      : currentSession()
        ? null
        : "/login",
  )

  createEffect(target, (next) => {
    if (next) navigate(next, { replace: true })
  })

  return () => (target() ? null : currentSession())
}

/**
 * Whether the login and sign-up pages should render. Their guard redirects a
 * signed-in visitor, so this only matters for the moment a sign-in lands on
 * the page, before the guard moves it on.
 */
export function useSignedOut(): Accessor<boolean> {
  return () => !currentSession()
}
