import { createEffect, onSettled } from "solid-js"

import { readPlayerVolume } from "@/lib/player-volume"

import type { PlayerStore } from "./video-player-store"
import { readPlaybackClock, toPlaybackTime } from "./video-player-timeline"
import type { MediaPlaybackRange } from "./video-player-types"

type ResumeState = { time: number; play: boolean }
type SourceState = { identity: string; mediaKey: string }

/** Mutable flags the player's handlers share. */
export type PlaybackFlags = {
  /** Bumped to drop the result of an outdated `play()` request. */
  playRequestId: number
  /** Whether playback reached the end of the playback range. */
  rangeEnded: boolean
}

/** Marks the current source's first frame on screen, once per source. */
export function useRenderedFrame(
  store: PlayerStore,
  onFrameReady: () => (() => void) | undefined,
) {
  return () => {
    if (store.get().hasRenderedFrame) return
    store.set({ hasRenderedFrame: true })
    onFrameReady()?.()
  }
}

/**
 * Resets player state when the source changes and applies the start position
 * once metadata loads. A new `identity` starts over from `initialTime`; a new
 * `mediaKey` for the same identity (quality or range switch) reloads the
 * element and resumes where playback was. Returns the `loadedmetadata`
 * handler. Option accessors are read at call time.
 */
export function useSourceLoading(options: {
  store: PlayerStore
  video: () => HTMLVideoElement | undefined
  identity: () => string
  mediaKey: () => string
  playbackRange: () => MediaPlaybackRange | undefined
  durationHint: () => number | undefined
  initialTime: () => number
  autoPlay: () => boolean
  isCoarsePointer: () => boolean
  flags: PlaybackFlags
  setPlayingState: (playing: boolean) => void
  clearBuffering: () => void
  clearChromeHideTimer: () => void
  syncBuffered: () => void
  playInternal: (reportBlocked?: boolean) => Promise<void>
  markFrameRendered: () => void
}) {
  const { store, flags } = options
  let resume: ResumeState | null = null
  let prevSource: SourceState | null = null

  const handleLoadedMetadata = () => {
    const element = options.video()
    if (!element) return
    const clock = readPlaybackClock(
      element,
      options.playbackRange(),
      options.durationHint(),
    )
    const nextDuration = clock.duration
    const { volume, muted } = readPlayerVolume()
    element.volume = volume
    element.muted = muted
    element.playbackRate = store.get().playbackRate
    store.set({
      duration: nextDuration,
      bufferedEnd: 0,
      status: { kind: "ready" },
    })
    options.clearBuffering()

    const pending = resume
    resume = null
    if (pending) {
      const target =
        nextDuration > 0 ? Math.min(pending.time, nextDuration) : pending.time
      try {
        element.currentTime = clock.toMediaTime(target)
      } catch {
        // Seeking can throw before the element has a seekable range.
      }
      store.set({ currentTime: target })
      if (pending.play) void options.playInternal(false)
      options.syncBuffered()
      return
    }

    const target = toPlaybackTime(
      options.initialTime(),
      nextDuration,
      undefined,
    )
    const mediaTarget = clock.toMediaTime(target)
    if (element.currentTime !== mediaTarget) element.currentTime = mediaTarget
    store.set({ currentTime: target })
    if (options.autoPlay()) void options.playInternal(false)
    options.syncBuffered()
  }

  const resetForSource = (isNewMedia: boolean, isElementReload: boolean) => {
    if (isElementReload) {
      flags.playRequestId += 1
      store.set({
        status: { kind: "loading" },
        bufferedEnd: 0,
        hasRenderedFrame: false,
      })
    }
    options.clearBuffering()
    options.clearChromeHideTimer()
    store.set({
      chromeVisible: !(options.isCoarsePointer() && options.autoPlay()),
    })

    if (isNewMedia) {
      resume = null
      store.set({ duration: 0, currentTime: 0, posterHeld: true })
      options.setPlayingState(false)
      flags.rangeEnded = false
    } else {
      const { currentTime, playing } = store.get()
      resume = { time: currentTime, play: playing }
    }

    if (!isElementReload) return
    const element = options.video()
    if (!element) return
    if (element.readyState >= HTMLMediaElement.HAVE_METADATA)
      handleLoadedMetadata()
    if (element.readyState >= HTMLMediaElement.HAVE_CURRENT_DATA)
      options.markFrameRendered()
  }

  // Runs after the element took the new `src`, like the legacy effect did.
  // The reset itself runs in a microtask: it is handler work (it reads the
  // current props and calls back into the player), and a microtask still
  // lands before the element fires any media event for the new source.
  let disposed = false
  onSettled(() => () => {
    disposed = true
  })
  createEffect(
    () => ({ identity: options.identity(), mediaKey: options.mediaKey() }),
    (next) => {
      const previous = prevSource
      const isNewMedia = !previous || previous.identity !== next.identity
      const isElementReload = !previous || previous.mediaKey !== next.mediaKey
      if (!isNewMedia && !isElementReload) return
      prevSource = next
      queueMicrotask(() => {
        if (!disposed) resetForSource(isNewMedia, isElementReload)
      })
    },
  )

  return handleLoadedMetadata
}

/**
 * Stops or loops playback at the end of a playback range, which the element
 * does not know about, and reports the end of playback. Returns the
 * `timeupdate` and `ended` handlers.
 */
export function usePlaybackEnd(options: {
  video: () => HTMLVideoElement | undefined
  playbackRange: () => MediaPlaybackRange | undefined
  durationHint: () => number | undefined
  loop: () => boolean
  flags: PlaybackFlags
  setPlayingState: (playing: boolean) => void
  syncTime: () => void
  syncBuffered: () => void
  playInternal: (reportBlocked?: boolean) => Promise<void>
  onEnded: () => (() => void) | undefined
}) {
  const { flags } = options

  const handleTimeUpdate = () => {
    options.syncTime()
    options.syncBuffered()
    const element = options.video()
    const range = options.playbackRange()
    if (!element || !range || flags.rangeEnded) return
    const clock = readPlaybackClock(element, range, options.durationHint())
    if (!(clock.duration > 0) || clock.currentTime < clock.duration - 0.01)
      return

    flags.rangeEnded = true
    if (options.loop()) {
      element.currentTime = clock.toMediaTime(0)
      flags.rangeEnded = false
      void options.playInternal(false)
      return
    }
    element.pause()
    options.setPlayingState(false)
    options.onEnded()?.()
  }

  const handleEnded = () => {
    options.setPlayingState(false)
    options.syncTime()
    if (options.playbackRange() && options.loop()) {
      flags.rangeEnded = false
      void options.playInternal(false)
      return
    }
    if (flags.rangeEnded) return
    flags.rangeEnded = true
    options.onEnded()?.()
  }

  return { handleTimeUpdate, handleEnded }
}
