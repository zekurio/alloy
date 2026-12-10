import type { RouteProps } from "@solidjs/router"

import { ProfileGamesSection } from "@/components/routes/profile/profile-games-section"

/** `/u/:username/games`. */
export default function ProfileGamesTab(
  props: RouteProps<"/u/:username/games">,
) {
  return <ProfileGamesSection username={props.params.username} />
}
