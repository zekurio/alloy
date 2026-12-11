import { type Accessor } from "solid-js"

import { currentSession } from "./session"

/**
 * Whether the login and sign-up pages should render. Their guard redirects a
 * signed-in visitor, so this only matters for the moment a sign-in lands on
 * the page, before the guard moves it on.
 */
export function useSignedOut(): Accessor<boolean> {
  return () => !currentSession()
}
