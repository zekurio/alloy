import type { SearchParams } from "@solidjs/router"

import { searchFlag, useRouteSearch } from "@/lib/route-search"

import { RoutePlaceholder } from "../route-placeholder"

export interface RecoveryKeySearch {
  /** Continue to the welcome dialog, as a normal sign-up does. */
  welcome?: true
}

export function parseRecoveryKeySearch(
  search: SearchParams,
): RecoveryKeySearch {
  return searchFlag(search.welcome) ? { welcome: true } : {}
}

/**
 * `/recovery-key` (guards: `requireSignedIn`, passkeys on): the step right
 * after a passkey sign-up, which makes the account's first recovery key and
 * shows it once.
 */
export default function RecoveryKeyPage() {
  const search = useRouteSearch(parseRecoveryKeySearch)
  return (
    <RoutePlaceholder route="recovery-key" values={[["search", search()]]} />
  )
}
