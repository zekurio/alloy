import type { RouteProps } from "@solidjs/router"

import { Navigate } from "../navigate"

/** `/u/:username` opens on the Posts tab. */
export default function ProfileIndexRedirect(
  props: RouteProps<"/u/:username">,
) {
  return (
    <Navigate href={`/u/${encodeURIComponent(props.params.username)}/all`} />
  )
}
