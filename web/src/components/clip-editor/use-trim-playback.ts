import { createMemo, createSignal, type Accessor } from "solid-js"

import { useFrameLoop } from "@/components/video/video-player-hooks"
import type { VideoPlayerHandle } from "@/components/video/video-player-types"

export const MIN_TRIM_MS = 1000
/** Tolerance when deciding whether the trim still covers the full clip. */
const FULL_CLIP_TOLERANCE_MS = 50

export type TrimRange = { startMs: number; endMs: number }

type Timeline = { durationMs: number; trim: TrimRange }

/** A plain value, or an accessor for one read where it is used. */
type MaybeAccessor<T> = T | Accessor<T>

function read<T>(value: MaybeAccessor<T>): T {
  // SAFETY: none of the option values is itself a function, so a function
  // here is always the accessor form.
  return typeof value === "function" ? (value as Accessor<T>)() : value
}

/** Persisted trim representation: a full-range selection is stored as null. */
export function toPersistedTrimRange(
  trim: TrimRange,
  trimmed: boolean,
): TrimRange | null {
  return trimmed
    ? { startMs: Math.round(trim.startMs), endMs: Math.round(trim.endMs) }
    : null
}

export function sameTrimRange(
  left: TrimRange | null,
  right: TrimRange | null,
): boolean {
  if (left === null || right === null) return left === right
  return left.startMs === right.startMs && left.endMs === right.endMs
}

function seedTimeline(
  initialDurationMs: number,
  initialTrim: TrimRange | undefined,
): Timeline {
  return {
    durationMs: initialDurationMs,
    trim: initialTrim
      ? {
          startMs: Math.min(
            Math.max(0, initialTrim.startMs),
            Math.max(0, initialDurationMs - MIN_TRIM_MS),
          ),
          endMs: Math.max(
            Math.min(initialDurationMs, initialTrim.endMs),
            Math.min(initialDurationMs, initialTrim.startMs + MIN_TRIM_MS),
          ),
        }
      : { startMs: 0, endMs: initialDurationMs },
  }
}

/**
 * The single-range trim state machine shared by the upload editor and the
 * uploaded clip editor: one kept source range, the playhead in source time,
 * and playback that loops within the trimmed range.
 *
 * `initialDurationMs` and `initialTrim` seed the state once (pass values or
 * accessors); `canTrim` is read on every change. Everything returned is an
 * accessor or a handler. Pass `playerRef` to the player's `playerRef` prop.
 */
export function useTrimPlayback(options: {
  initialDurationMs: MaybeAccessor<number>
  initialTrim?: MaybeAccessor<TrimRange | undefined>
  canTrim?: MaybeAccessor<boolean>
}) {
  let player: VideoPlayerHandle | null = null
  const playerRef = (handle: VideoPlayerHandle | null) => {
    player = handle
  }
  const [playing, setPlaying] = createSignal(false)
  const canTrim = () =>
    options.canTrim === undefined ? true : read(options.canTrim)
  // Mount-time fact: whether the trim was seeded from persisted bounds. A
  // seeded end is a real cut point, so duration adoption must never treat it
  // as an "untouched full range" and expand it.
  let seededTrim = false
  // The latest playhead position, readable anywhere without tracking.
  let latestMs = 0
  // The trim is fitted into the duration, so the two change together. The
  // seed is taken once; later changes to the inputs don't reset an edit.
  const [timeline, setTimeline] = createSignal<Timeline>((previous) => {
    if (previous) return previous
    const initialTrim =
      options.initialTrim === undefined ? undefined : read(options.initialTrim)
    seededTrim = initialTrim !== undefined
    const seeded = seedTimeline(read(options.initialDurationMs), initialTrim)
    latestMs = seeded.trim.startMs
    return seeded
  })
  const durationMs = createMemo(() => timeline().durationMs)
  const trim = createMemo(() => timeline().trim, {
    equals: (a, b) => a.startMs === b.startMs && a.endMs === b.endMs,
  })
  const setTrim = (next: TrimRange) => {
    setTimeline((current) => ({ ...current, trim: next }))
  }

  // The playhead moves every animation frame while playing. `currentMs` is
  // the reactive read for what renders it; `getCurrentMs` is always the
  // latest value (a signal read lags until the next flush), and
  // `subscribeCurrentMs` lets a view place the playhead imperatively.
  const [currentMsValue, setCurrentMsSignal] = createSignal<number | null>(null)
  const currentMs = () => currentMsValue() ?? trim().startMs
  const currentMsListeners = new Set<() => void>()
  const getCurrentMs = () => latestMs
  const setCurrentMs = (next: number) => {
    latestMs = next
    setCurrentMsSignal(next)
    for (const listener of currentMsListeners) listener()
  }
  const subscribeCurrentMs = (listener: () => void) => {
    currentMsListeners.add(listener)
    return () => {
      currentMsListeners.delete(listener)
    }
  }

  // While playing, follow the player every animation frame and loop playback
  // back to the trim start when it runs past the trim end.
  useFrameLoop(playing, () => {
    if (!player) return
    const sourceMs = player.getCurrentTime() * 1000
    const { startMs, endMs } = trim()
    if (endMs > startMs && sourceMs >= endMs - 10) {
      player.seek(startMs / 1000)
      setCurrentMs(startMs)
    } else {
      setCurrentMs(sourceMs)
    }
  })

  const handleTimeUpdate = () => {
    // The player reports the real duration once metadata lands; adopt it and
    // re-fit the trim into the actual media bounds.
    const reported = Math.round((player?.getDuration() ?? 0) * 1000)
    if (reported <= 0 || reported === durationMs()) return
    setTimeline((current) =>
      current.durationMs === reported
        ? current
        : {
            durationMs: reported,
            trim: {
              startMs: Math.min(
                current.trim.startMs,
                Math.max(0, reported - MIN_TRIM_MS),
              ),
              // An untouched full-range trim simply adopts the new duration. A
              // seeded trim keeps its end — even one that happens to sit at the
              // previously known duration — and only clamps into the real media.
              endMs:
                current.trim.endMs <= 0 ||
                (!seededTrim &&
                  current.trim.endMs >=
                    current.durationMs - FULL_CLIP_TOLERANCE_MS)
                  ? reported
                  : Math.min(current.trim.endMs, reported),
            },
          },
    )
  }

  const seek = (sourceMs: number) => {
    const clamped = Math.min(Math.max(0, sourceMs), durationMs() || sourceMs)
    setCurrentMs(clamped)
    player?.seek(clamped / 1000, false)
  }

  const togglePlayback = () => {
    if (!player) return
    if (playing()) {
      player.pause()
      return
    }
    // Restart from the trim start once the range has fully played, and pull
    // a playhead parked before the range into it.
    const { startMs, endMs } = trim()
    let target = getCurrentMs()
    if (target >= endMs - 10 || target < startMs) {
      target = startMs
      setCurrentMs(target)
    }
    if (Math.abs(player.getCurrentTime() * 1000 - target) > 80) {
      player.seek(target / 1000)
    }
    void player.play()
  }

  const stopPlayback = () => {
    if (!player) return
    player.pause()
    // Seek without resuming: the player still reports "playing" until the
    // pause event lands, so a plain seek would restart playback.
    const { startMs } = trim()
    setCurrentMs(startMs)
    player.seek(startMs / 1000, false)
  }

  const handleEnded = () => {
    seek(trim().startMs)
    void player?.play()
  }

  // Trim handles update live while dragging: the edge follows the pointer
  // and the (paused) player scrubs to the cut frame.
  const handleTrimStartChange = (sourceMs: number) => {
    if (!canTrim()) return
    const clamped = Math.round(
      Math.min(Math.max(0, sourceMs), trim().endMs - MIN_TRIM_MS),
    )
    setTimeline((current) => ({
      ...current,
      trim: { ...current.trim, startMs: clamped },
    }))
    player?.pause()
    setCurrentMs(clamped)
    player?.seek(clamped / 1000, false)
  }

  const handleTrimEndChange = (sourceMs: number) => {
    if (!canTrim()) return
    const clamped = Math.round(
      Math.max(Math.min(durationMs(), sourceMs), trim().startMs + MIN_TRIM_MS),
    )
    setTimeline((current) => ({
      ...current,
      trim: { ...current.trim, endMs: clamped },
    }))
    player?.pause()
    setCurrentMs(clamped)
    player?.seek(clamped / 1000, false)
  }

  // Dragging the grab bar slides the whole kept range: length is preserved,
  // both edges clamp to the media bounds, and the (paused) player scrubs to
  // the new cut-in frame.
  const handleTrimMove = (sourceStartMs: number) => {
    if (!canTrim()) return
    const { startMs, endMs } = trim()
    const lengthMs = endMs - startMs
    if (lengthMs <= 0) return
    const maxStartMs = Math.max(0, durationMs() - lengthMs)
    const clamped = Math.round(Math.min(Math.max(0, sourceStartMs), maxStartMs))
    setTrim({ startMs: clamped, endMs: clamped + lengthMs })
    player?.pause()
    setCurrentMs(clamped)
    player?.seek(clamped / 1000, false)
  }

  const resetTrim = () => {
    setTrim({ startMs: 0, endMs: durationMs() })
  }

  const rangeMs = createMemo(() => Math.max(0, trim().endMs - trim().startMs))
  const trimmed = createMemo(
    () =>
      durationMs() > 0 &&
      (trim().startMs > FULL_CLIP_TOLERANCE_MS ||
        trim().endMs < durationMs() - FULL_CLIP_TOLERANCE_MS),
  )

  return {
    /** Ref callback for the player's imperative handle. */
    playerRef,
    /** The player's handle, or null before it mounts. Not reactive. */
    player: () => player,
    playing,
    setPlaying,
    durationMs,
    trim,
    setTrim,
    currentMs,
    subscribeCurrentMs,
    getCurrentMs,
    setCurrentMs,
    rangeMs,
    trimmed,
    handleTimeUpdate,
    seek,
    togglePlayback,
    stopPlayback,
    handleEnded,
    handleTrimStartChange,
    handleTrimEndChange,
    handleTrimMove,
    resetTrim,
  }
}

export type TrimPlayback = ReturnType<typeof useTrimPlayback>
