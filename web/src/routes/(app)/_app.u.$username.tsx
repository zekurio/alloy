import type { RouteProps } from "@solidjs/router"

import { AppMain } from "@/ui/components/app-shell"

import { RoutePlaceholder } from "../route-placeholder"

/**
 * `/u/:username`: a profile's layout; `props.children` is the active tab.
 * Legacy renders, in `AppMain class="!px-0 !pt-0"`: `ProfileIdentity` (or its
 * skeleton, or "Couldn't load profile"), then `ProfileTabsNav` and the tab
 * in a padded column, with `BlockedGate` over it for a blocked user; a 404
 * shows "User not found" / "This user doesn't exist." in a panel.
 */
export default function UserProfileLayout(props: RouteProps<"/u/:username">) {
  return (
    <AppMain class="!px-0 !pt-0">
      <RoutePlaceholder
        route="profile layout"
        values={[["username", props.params.username]]}
      >
        <nav class="flex gap-3 underline">
          <a href={`/u/${encodeURIComponent(props.params.username)}/all`}>
            all
          </a>
          <a href={`/u/${encodeURIComponent(props.params.username)}/games`}>
            games
          </a>
        </nav>
      </RoutePlaceholder>
      <div class="px-[var(--app-content-padding)]">{props.children}</div>
    </AppMain>
  )
}
