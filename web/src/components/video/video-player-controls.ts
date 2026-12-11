import { onSettled } from "solid-js"
import type { Accessor } from "solid-js"

import {
  exitFullscreenBestEffort,
  isFullscreenElement,
  requestFullscreenBestEffort,
} from "@/lib/fullscreen"
import {
  flushPlayerVolume,
  readPlayerVolume,
  writePlayerVolume,
} from "@/lib/player-volume"
import { useDocumentEvent } from "@/ui/hooks/use-document-event"

import type { PlayerCoreProps } from "./video-player-core-types"
import type { VideoKeyCommand } from "./video-player-shell"
import type { PlayerStore } from "./video-player-store"

interface VideoPlayerControlsOptions {
  store: PlayerStore
  container: () => HTMLDivElement | undefined
  getCurrentTime: () => number
  getDuration: () => number
  isCoarsePointer: Accessor<boolean>
  pauseInternal: () => void
  playerRef: () => PlayerCoreProps["playerRef"]
  playInternal: (reportBlocked?: boolean) => Promise<void>
  seekInternal: (targetSec: number, keepPlaying?: boolean) => void
  setChromeVisible: (visible: boolean) => void
  shortcutBounds: () => PlayerCoreProps["shortcutBounds"]
  video: () => HTMLVideoElement | undefined
}

export function useVideoPlayerControls(options: VideoPlayerControlsOptions) {
  const { store, video, playInternal, pauseInternal, seekInternal } = options

  // Volume lives in the shared player-volume store. The element is written
  // here too, inside the gesture, so unmuting counts as user activation for
  // the play() that may follow.
  const setMuted = (next: boolean) => {
    const element = video()
    if (element) element.muted = next
    writePlayerVolume({ volume: readPlayerVolume().volume, muted: next })
  }

  const setVolume = (next: number) => {
    const clamped = Math.max(0, Math.min(1, next))
    const nextMuted = clamped > 0 ? false : readPlayerVolume().muted
    const element = video()
    if (element) {
      element.volume = clamped
      element.muted = nextMuted
    }
    writePlayerVolume({ volume: clamped, muted: nextMuted })
  }

  const setPlaybackRate = (playbackRate: number) => {
    store.set({ playbackRate })
    const element = video()
    if (element) element.playbackRate = playbackRate
  }

  // The handle reads everything at call time, so it is handed out once.
  onSettled(() => {
    const playerRef = options.playerRef()
    if (!playerRef) return
    playerRef({
      play: () => playInternal(),
      pause: () => pauseInternal(),
      seek: (seconds: number, keepPlaying?: boolean) =>
        seekInternal(seconds, keepPlaying),
      getCurrentTime: options.getCurrentTime,
      getDuration: options.getDuration,
      setVolume,
      setMuted,
      setPlaybackRate,
    })
    return () => playerRef(null)
  })

  const togglePlay = () => {
    const element = video()
    if (!element) return
    if (element.paused || element.ended) {
      void playInternal()
      return
    }
    pauseInternal()
  }

  const toggleMute = () => setMuted(!readPlayerVolume().muted)

  const volumeBy = (delta: number) => {
    setVolume(readPlayerVolume().volume + delta)
  }

  const seekBy = (deltaSec: number) =>
    seekInternal(options.getCurrentTime() + deltaSec)

  const toggleFullscreen = () => {
    const element = options.container()
    if (!element) return
    if (isFullscreenElement(element)) {
      exitFullscreenBestEffort("video player")
      return
    }
    requestFullscreenBestEffort(element, "video player")
  }

  // Entering or leaving fullscreen re-reveals the chrome, and on touch
  // devices releases the orientation lock so the clip can rotate. Other
  // elements' fullscreen changes fire here too, hence the remembered state.
  let wasFullscreen = false
  useDocumentEvent("fullscreenchange", () => {
    const fullscreen = isFullscreenElement(options.container())
    if (fullscreen === wasFullscreen) return
    wasFullscreen = fullscreen
    if (fullscreen && options.isCoarsePointer()) unlockOrientation()
    options.setChromeVisible(true)
  })

  const keyCommand: VideoKeyCommand = {
    togglePlay,
    toggleMute,
    seekBy,
    seekTo: (seconds) =>
      seekInternal(Number.isFinite(seconds) ? seconds : store.get().duration),
    seekPercent: (percent) => {
      const bounds = options.shortcutBounds()
      const start = Math.max(0, bounds?.start ?? 0)
      const end =
        bounds?.end !== undefined && Number.isFinite(bounds.end)
          ? bounds.end
          : store.get().duration
      const span = Math.max(0, end - start)
      seekInternal(start + span * Math.min(1, Math.max(0, percent)))
    },
    volumeBy,
    toggleFullscreen,
  }

  return {
    keyCommand,
    setPlaybackRate,
    setVolume,
    finishVolumeChange: flushPlayerVolume,
    toggleFullscreen,
    toggleMute,
    togglePlay,
  }
}

// `ScreenOrientation.unlock` is missing from some engines (and from older
// DOM typings), so probe for it.
function unlockOrientation(): void {
  const orientation: (ScreenOrientation & { unlock?: () => void }) | undefined =
    screen.orientation
  orientation?.unlock?.()
}
