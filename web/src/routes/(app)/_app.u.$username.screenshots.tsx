import type { RouteProps } from "@solidjs/router"

import { parseProfileClipSearch } from "@/lib/profile-all-search"
import { useRouteSearch } from "@/lib/route-search"

import { Navigate } from "../navigate"

/**
 * Screenshots are part of the profile's Posts view now; old links land
 * there with the Screenshots filter on.
 */
export default function ProfileScreenshotsRedirect(
  props: RouteProps<"/u/:username/screenshots">,
) {
  const search = useRouteSearch(parseProfileClipSearch)
  const href = () => {
    const query = new URLSearchParams()
    const { sort, game } = search()
    if (sort) query.set("sort", sort)
    if (game) query.set("game", game)
    query.set("media", "image")
    return `/u/${encodeURIComponent(props.params.username)}/all?${query}`
  }
  return <Navigate href={href()} />
}
