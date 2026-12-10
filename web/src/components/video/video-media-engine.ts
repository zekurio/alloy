import { createEffect, createMemo, createSignal } from "solid-js"

import { canPlayContainer, canPlaySource } from "@/lib/media-capability"
import { createObjectUrl, revokeObjectUrl } from "@/lib/object-url"

import type { MediaPlaybackRange } from "./video-player-types"
import type { SourceSpec } from "./video-source"

export interface RenditionSource {
  name: string
  url: string
  /**
   * RFC 6381 codec string. Null for a local file, whose codecs are unknown:
   * its container alone decides whether it is offered.
   */
  codecs: string | null
  /** Container MIME type, e.g. "video/mp4". */
  contentType: string
}

/** Progressive playback config, source entry first. */
export interface RenditionPlayback {
  /** Quality tiers, best first; index 0 is the source. */
  sources: RenditionSource[]
  /** Always a concrete name — no null/Auto. */
  selected: string
  /**
   * True when the viewer chose the tier from the quality menu. Pinned tiers
   * opt out of stall-based downgrades; fatal media errors still step down.
   */
  pinned: boolean
  /** Called when the active tier fails and a lower playable tier exists. */
  onFallback: (name: string) => void
}

/** Consecutive `waiting` events within the window that trigger a downgrade. */
const STALL_EVENT_LIMIT = 4
const STALL_EVENT_WINDOW_MS = 30_000
/** Playback frozen for this long while playing triggers a downgrade. */
const STALL_FREEZE_MS = 5_000
const STALL_POLL_MS = 1_000
/** Buffer misses right after a seek are normal, not a bandwidth signal. */
const SEEK_GRACE_MS = 1_000

/**
 * Capability-filtered tiers plus the effective active tier: the selected
 * name when playable, else the best playable tier (index 0, best-first),
 * else null. Shared by the engine and the player's quality menu so the
 * highlight always matches what actually plays.
 */
export function resolvePlayback(sources: RenditionSource[], selected: string) {
  const playable = sources.filter((source) =>
    source.codecs === null
      ? canPlayContainer(source.contentType)
      : canPlaySource(source.contentType, source.codecs),
  )
  const active =
    playable.find((source) => source.name === selected) ?? playable[0] ?? null
  return { playable, active }
}

/**
 * Resolve what the <video> element should actually play. File sources map to
 * an object URL; URL sources with renditions play the selected tier, falling
 * back to the best playable tier if the selection is missing or unplayable.
 * Two signals step down one playable tier (never up, fireshare-style): a
 * fatal media error routed through `onMediaError`, and — unless the viewer
 * pinned a tier — repeated buffering or a multi-second freeze during
 * playback. `mediaKey` identifies the element's effective media: it changes
 * exactly when the element will reload, so the player can capture resume
 * state.
 */
export function useMediaEngine(
  spec: () => SourceSpec,
  video: () => HTMLVideoElement | undefined,
  renditionPlayback: () => RenditionPlayback | null | undefined,
  playbackRange: () => MediaPlaybackRange | undefined,
) {
  const [objectUrl, setObjectUrl] = createSignal<string | null>(null)
  const [switchingRendition, setSwitchingRendition] = createSignal(false)

  // Object URL lifecycle for local File sources.
  createEffect(spec, (current) => {
    if (current.kind !== "file") {
      setObjectUrl(null)
      return
    }
    const url = createObjectUrl(current.file, "media source URL")
    setObjectUrl(url)
    return () => revokeObjectUrl(url, "media source URL")
  })

  const resolved = createMemo(() => {
    const current = spec()
    const playback = renditionPlayback()
    return current.kind === "url" && playback
      ? resolvePlayback(playback.sources, playback.selected)
      : { playable: [], active: null }
  })
  const sourcesKey = createMemo(() =>
    resolved()
      .playable.map((source) => source.url)
      .join("|"),
  )
  const activeUrl = createMemo(() => resolved().active?.url ?? null)
  const activeIndex = () => {
    const { playable, active } = resolved()
    return active ? playable.indexOf(active) : -1
  }

  const onMediaError = () => {
    const index = activeIndex()
    const next = index >= 0 ? resolved().playable[index + 1] : undefined
    if (!next) return false
    renditionPlayback()?.onFallback(next.name)
    return true
  }

  // Stall-based downgrade: repeated `waiting` events within a rolling window,
  // or playback frozen for several seconds, both signal that the active tier
  // outruns the connection. Suppressed for pinned tiers and around seeks
  // (keyframe-aligned buffer misses are normal), and paused in hidden tabs
  // where browsers throttle media on purpose.
  const stallFallbackName = createMemo(() => {
    const index = activeIndex()
    return !renditionPlayback()?.pinned && index >= 0
      ? (resolved().playable[index + 1]?.name ?? null)
      : null
  })
  // Its own memo, so a rebuilt playback config with the same callback
  // doesn't restart the stall counters.
  const fallbackCallback = createMemo(() => renditionPlayback()?.onFallback)
  createEffect(
    () => ({
      fallbackName: stallFallbackName(),
      url: activeUrl(),
      onFallback: fallbackCallback(),
    }),
    ({ fallbackName, url, onFallback }) => {
      if (!fallbackName || !url || !onFallback) return
      const element = video()
      if (!element) return

      const stepDown = () => onFallback(fallbackName)

      let lastSeekAt = 0
      const onSeeking = () => {
        lastSeekAt = Date.now()
      }
      const waitingTimestamps: number[] = []
      const onWaiting = () => {
        if (element.paused || element.seeking) return
        const now = Date.now()
        if (now - lastSeekAt < SEEK_GRACE_MS) return
        waitingTimestamps.push(now)
        while (
          waitingTimestamps.length > 0 &&
          now - waitingTimestamps[0] > STALL_EVENT_WINDOW_MS
        ) {
          waitingTimestamps.shift()
        }
        if (waitingTimestamps.length >= STALL_EVENT_LIMIT) stepDown()
      }
      element.addEventListener("seeking", onSeeking)
      element.addEventListener("waiting", onWaiting)

      let lastTime = element.currentTime
      let frozenSince: number | null = null
      const poll = window.setInterval(() => {
        if (
          element.paused ||
          element.ended ||
          element.seeking ||
          document.hidden ||
          element.currentTime !== lastTime
        ) {
          lastTime = element.currentTime
          frozenSince = null
          return
        }
        frozenSince ??= Date.now()
        if (Date.now() - frozenSince >= STALL_FREEZE_MS) stepDown()
      }, STALL_POLL_MS)

      return () => {
        element.removeEventListener("seeking", onSeeking)
        element.removeEventListener("waiting", onWaiting)
        window.clearInterval(poll)
      }
    },
  )

  // Surface a loading state while the element reloads for a rendition change
  // within the same source set (manual pin or a fallback step-down). New
  // clips reset load state through the player's mediaKey handling instead.
  let prevActive: { key: string; url: string } | null = null
  createEffect(
    () => ({ url: activeUrl(), key: sourcesKey() }),
    ({ url, key }) => {
      const previous = prevActive
      prevActive = url ? { key, url } : null
      if (!url || !previous || previous.key !== key || previous.url === url) {
        setSwitchingRendition(false)
        return
      }
      setSwitchingRendition(true)
      const element = video()
      const finish = () => setSwitchingRendition(false)
      const timer = window.setTimeout(finish, 5000)
      element?.addEventListener("canplay", finish, { once: true })
      return () => {
        window.clearTimeout(timer)
        element?.removeEventListener("canplay", finish)
      }
    },
  )

  const src = createMemo((): string | null => {
    const current = spec()
    if (current.kind === "file") return objectUrl()
    return activeUrl() ?? current.url
  })

  const mediaKey = createMemo((): string => {
    const current = spec()
    const range = playbackRangeKey(playbackRange())
    if (current.kind === "file") {
      const url = objectUrl()
      return url ? `file:${url}:${range}` : "file"
    }
    return `url:${activeUrl() ?? current.url}:${range}`
  })

  return {
    src,
    mediaKey,
    onMediaError,
    switchingRendition: () =>
      spec().kind === "url" && activeUrl() !== null && switchingRendition(),
  }
}

function playbackRangeKey(range: MediaPlaybackRange | undefined): string {
  return range ? `${range.start}-${range.end}` : "full"
}
