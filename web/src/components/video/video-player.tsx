import { createMemo, merge, omit } from "solid-js"

import type { RenditionPlayback } from "./video-media-engine"
import { PlayerCore } from "./video-player-core"
import type {
  MediaPlaybackRange,
  SharedPlayerProps,
} from "./video-player-types"
import { sourceSpecKey, toSourceSpec } from "./video-source"

export { useExternalVideoVolume, VolumeControl } from "./video-volume-control"

interface VideoPlayerProps extends SharedPlayerProps {
  src: string | File
  /** Rendition config for sources with committed tiers; src stays the fallback. */
  renditionPlayback?: RenditionPlayback | null
  poster?: string
  posterBlurHash?: string | null
  fallbackSeed?: string | number
  aspectRatio?: number
  sourceIdentity?: string
  controls?: boolean
  autoPlay?: boolean
  loop?: boolean
  /** Initial position in this player's zero-based timeline, in seconds. */
  initialTime?: number
  /** Window in `src` that maps to this player's zero-based timeline. */
  playbackRange?: MediaPlaybackRange
}

export function VideoPlayer(input: VideoPlayerProps) {
  const props = merge(
    { controls: true, autoPlay: false, loop: false, initialTime: 0 },
    input,
  )
  const rest = omit(props, "src", "sourceIdentity")
  const spec = createMemo(() => toSourceSpec(props.src))
  const identity = createMemo(
    () => props.sourceIdentity ?? sourceSpecKey(spec()),
  )

  return <PlayerCore {...rest} spec={spec()} identity={identity()} />
}
