import type { RouteProps } from "@solidjs/router"

import { parseProfileClipSearch } from "@/lib/profile-all-search"
import { useRouteSearch } from "@/lib/route-search"

import { RoutePlaceholder } from "../route-placeholder"

/**
 * `/u/:username/all`: the profile's Posts tab. Legacy renders
 * `ProfileClipsSection` with the user's clips, `sort` (default "recent"),
 * `gameSlug` and `media` (default "all") from the search.
 */
export default function ProfileAllTab(props: RouteProps<"/u/:username/all">) {
  const search = useRouteSearch(parseProfileClipSearch)
  return (
    <RoutePlaceholder
      route="profile posts"
      values={[
        ["username", props.params.username],
        ["sort", search().sort ?? "recent"],
        ["game", search().game ?? null],
        ["media", search().media ?? "all"],
      ]}
    />
  )
}
