import type { RouteProps } from "@solidjs/router"
import { createMemo, Loading, Show } from "solid-js"

import { ClipPermalinkModal } from "@/components/app/clip-permalink-modal"
import { getClipForPermalink } from "@/lib/clip-navigation"

/**
 * `/games/:gameId/clips/:clipId`: a clip's permalink, a modal over its game's
 * page. A clip the viewer can't see, or one that no longer exists, redirects
 * to the game page with a toast (`getClipForPermalink`) before the modal
 * opens, as the legacy loader did.
 */
export default function ClipModalRoute(
  props: RouteProps<"/games/:gameId/clips/:clipId">,
) {
  const clip = createMemo(() =>
    getClipForPermalink(props.params.clipId, props.params.gameId),
  )
  // The game page stays up underneath while the clip loads.
  return (
    <Loading fallback={null}>
      <Show when={clip()}>
        <ClipPermalinkModal
          clipId={props.params.clipId}
          gameId={props.params.gameId}
        />
      </Show>
    </Loading>
  )
}
