import { createEffect, createMemo, createSignal, onSettled } from "solid-js"
import type { Accessor } from "solid-js"

import { isFullscreenElement } from "@/lib/fullscreen"
import { useDocumentEvent } from "@/ui/hooks/use-document-event"

import type { PlayerStore } from "./video-player-store"
import type { MediaPlaybackRange } from "./video-player-types"
import { createPlayThresholdTracker } from "./video-player-view"

// Owns the auto-hide timer for the chrome bar, whose visibility lives in the
// player store. Kept out of PlayerCore so the timer and its scheduling can't
// be poked from unrelated code paths; the auto-hide effect and pointer
// handlers stay in the player and drive it through the returned setters.
export function useVideoChromeVisibility(
  store: PlayerStore,
  container: () => HTMLDivElement | undefined,
  isCoarsePointer: Accessor<boolean>,
) {
  let chromeHideTimer: number | null = null
  // The settings menu is anchored to the gear inside the bar, so hiding the
  // bar would slide the open menu with it. While pinned, nothing hides it.
  let chromePinned = false

  const setChromeVisible = (chromeVisible: boolean) => {
    if (!chromeVisible && chromePinned) return
    store.set({ chromeVisible })
  }

  const clearChromeHideTimer = () => {
    if (chromeHideTimer === null) return
    window.clearTimeout(chromeHideTimer)
    chromeHideTimer = null
  }

  const scheduleChromeHide = (delayMs = chromeHideDelay(isCoarsePointer())) => {
    clearChromeHideTimer()
    if (chromePinned) return
    chromeHideTimer = window.setTimeout(() => {
      chromeHideTimer = null
      if (!chromePinned) store.set({ chromeVisible: false })
    }, delayMs)
  }

  // Pinning reveals the bar and holds it; unpinning resumes auto-hide the way
  // the pointer handlers would have: hide at once if the mouse already left
  // the player, otherwise count down again while playing.
  const setChromePinned = (pinned: boolean) => {
    if (chromePinned === pinned) return
    chromePinned = pinned
    if (pinned) {
      clearChromeHideTimer()
      store.set({ chromeVisible: true })
      return
    }
    if (!isCoarsePointer() && !container()?.matches(":hover")) {
      clearChromeHideTimer()
      store.set({ chromeVisible: false })
    } else if (store.get().playing) {
      scheduleChromeHide()
    }
  }

  onSettled(() => clearChromeHideTimer)

  return {
    setChromeVisible,
    scheduleChromeHide,
    clearChromeHideTimer,
    setChromePinned,
  }
}

/** How long the chrome stays up after the last interaction. */
export function chromeHideDelay(isCoarsePointer: boolean): number {
  return isCoarsePointer ? 2600 : 1600
}

/** The player container while it is the fullscreen element, else null. */
export function useFullscreenContainer(
  container: () => HTMLDivElement | undefined,
): Accessor<HTMLDivElement | null> {
  const [changes, setChanges] = createSignal(0)
  useDocumentEvent("fullscreenchange", () => setChanges((count) => count + 1))
  return createMemo(() => {
    changes()
    const element = container()
    return element && isFullscreenElement(element) ? element : null
  })
}

/** Calls `onFrame` on every animation frame while `active` is true. */
export function useFrameLoop(
  active: Accessor<boolean>,
  onFrame: () => void,
): void {
  createEffect(active, (on) => {
    if (!on) return
    let rafId = 0
    const tick = () => {
      onFrame()
      rafId = requestAnimationFrame(tick)
    }
    rafId = requestAnimationFrame(tick)
    return () => cancelAnimationFrame(rafId)
  })
}

/**
 * Returns a check to run on each clock sync; it calls `onPlayThreshold`
 * once a fifth of the clip has been watched. Inputs are read at call time.
 */
export function usePlayThreshold(options: {
  identity: () => string
  playbackRange: () => MediaPlaybackRange | undefined
  durationHint: () => number | undefined
  onPlayThreshold: () => (() => void) | undefined
}): (video: HTMLVideoElement) => void {
  let trackPlayback: ReturnType<typeof createPlayThresholdTracker> | null = null
  return (video) => {
    const callback = options.onPlayThreshold()
    if (!callback) return
    trackPlayback ??= createPlayThresholdTracker()
    const qualified = trackPlayback({
      identity: options.identity(),
      played: video.played,
      mediaDuration: video.duration,
      playbackRange: options.playbackRange(),
      durationHint: options.durationHint(),
    })
    if (qualified) callback()
  }
}
