import type { SearchParams } from "@solidjs/router"

import { OAUTH_LINK_QUERY_KEY } from "@/lib/contracts"
import { sanitizeLoginRedirect } from "@/lib/login-redirect"
import { publicConfig } from "@/lib/public-config"
import { searchFlag, useRouteSearch } from "@/lib/route-search"

import { RoutePlaceholder } from "../route-placeholder"

export interface LoginSearch {
  /** Same-origin path to continue to after signing in. */
  redirect?: string
  /** A sign-in found the account disabled: offer reactivation. */
  reactivate?: true
  /** The OIDC callback kept a sign-in to link (`?link=true`). */
  link?: true
}

export function parseLoginSearch(search: SearchParams): LoginSearch {
  const result: LoginSearch = {}
  const target = sanitizeLoginRedirect(search.redirect)
  if (target) result.redirect = target
  if (searchFlag(search.reactivate)) result.reactivate = true
  if (searchFlag(search[OAUTH_LINK_QUERY_KEY])) result.link = true
  return result
}

/**
 * `/login` (guard: `redirectSignedInUnlessLinking`). Legacy renders
 * `LoginPageInner config redirect reactivate`, or `OAuthLinkPage` when the
 * link flag is set and `getPendingOAuthLink` (with `config.oidc` set) finds
 * a pending link; a crafted link URL without one shows the normal page, and
 * a signed-in visitor without one goes home.
 */
export default function LoginPage() {
  const search = useRouteSearch(parseLoginSearch)
  return (
    <RoutePlaceholder
      route="login"
      values={[
        ["search", search()],
        ["oidc", publicConfig().oidc],
        ["passkeyEnabled", publicConfig().passkeyEnabled],
      ]}
    />
  )
}
