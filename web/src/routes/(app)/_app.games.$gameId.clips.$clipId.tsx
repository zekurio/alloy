import type { RouteProps } from "@solidjs/router"

import { RoutePlaceholder } from "../route-placeholder"

/**
 * `/games/:gameId/clips/:clipId`: a clip's permalink, a modal over its game's
 * page. Legacy renders `ClipPermalinkModal clipId gameId` and its loader
 * (`ensureClipForPermalink`) moves a wrong game slug to the canonical one.
 */
export default function ClipModalRoute(
  props: RouteProps<"/games/:gameId/clips/:clipId">,
) {
  return (
    <div class="bg-background/80 fixed inset-0 z-40 grid place-items-center">
      <RoutePlaceholder
        route="clip permalink modal"
        values={[
          ["gameId", props.params.gameId],
          ["clipId", props.params.clipId],
        ]}
      >
        <a href={`/games/${encodeURIComponent(props.params.gameId)}`}>close</a>
      </RoutePlaceholder>
    </div>
  )
}
