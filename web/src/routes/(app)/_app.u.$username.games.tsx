import type { RouteProps } from "@solidjs/router"

import { RoutePlaceholder } from "../route-placeholder"

/** `/u/:username/games`. Legacy renders `ProfileGamesSection username`. */
export default function ProfileGamesTab(
  props: RouteProps<"/u/:username/games">,
) {
  return (
    <RoutePlaceholder
      route="profile games"
      values={[["username", props.params.username]]}
    />
  )
}
