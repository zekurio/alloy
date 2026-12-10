import { t } from "@alloy/i18n"
import { createMemo, createSignal, merge, Show } from "solid-js"

import { apiUrl } from "@/api/client"
import type { ClipRendition, ClipStatus, EncodeStage } from "@/api/schema.gen"
import { ImageZoomControls, useImageZoom } from "@/components/media/image-zoom"
import {
  encodeStageLabel,
  QueueProgressBar,
} from "@/components/upload/queue-progress"
import {
  resolvePlayback,
  type RenditionPlayback,
  type RenditionSource,
} from "@/components/video/video-media-engine"
import { VideoPlayer } from "@/components/video/video-player"
import { compareRenditions } from "@/lib/contracts"
import { Button } from "@/ui/components/button"
import { MediaPlaceholder } from "@/ui/components/media-placeholder"
import { useImageLoaded } from "@/ui/hooks/use-image-loaded"
import { RefreshCwIcon } from "@/ui/icons"
import { toast } from "@/ui/lib/toast"
import { cn } from "@/ui/lib/utils"

// Rendition names are resolution tiers ("1080p60"), so "source" never collides.
const SOURCE_QUALITY_ID = "source"

/** Legacy name of the v1 `ClipRendition`. */
type ClipRenditionRef = ClipRendition

interface ClipPlayerProps {
  /** Real clip id: drives the stream URL and the default poster. */
  clipId: string
  /** MIME type of the default playback asset; absent while the clip is processing. */
  playbackContentType?: string | null
  /** RFC 6381 source codecs; null while media processing is incomplete. */
  sourceCodecs?: string | null
  /** Cache-busting version of the published source; changes on republish. */
  sourceVersion?: string | null
  /** Committed quality tiers, highest first. Empty while none are prepared. */
  renditions?: ClipRenditionRef[]
  durationMs?: number | null
  thumbnail?: string | null
  thumbnailBlurHash?: string | null
  fallbackSeed?: string | number
  status?: ClipStatus
  encodeProgress?: number
  /** Active encode stage, for the processing-state label over the poster. */
  encodeStage?: EncodeStage | null
  encodeTier?: string | null
  encodeTierIndex?: number | null
  encodeTierCount?: number | null
  /** Human-readable failure detail shown in the failed state. */
  failureReason?: string | null
  /** Owner/admin viewers get a Retry affordance in the failed state. */
  canRetry?: boolean
  onRetry?: () => void
  retryPending?: boolean
  onPlayThreshold?: () => void
  onEnded?: () => void
  onPlaybackError?: (message: string) => void
  class?: string
  maxDisplayHeight?: string
  chromeSize?: "default" | "compact"
  autoPlay?: boolean
  enableHorizontalSeekShortcuts?: boolean
  /** Override the default 16:9 playback viewport. */
  aspectRatio?: number
}

const DEFAULT_ASPECT_RATIO = 16 / 9

// The v1 media routes, versioned with `v` so a republish busts caches.
function clipSourceFileUrl(clipId: string, version?: string): string {
  return apiUrl("getClipSource", { path: { clipId }, query: { v: version } })
}

function clipRenditionFileUrl(
  clipId: string,
  name: string,
  version?: string,
): string {
  return apiUrl("getClipRendition", {
    path: { clipId, name },
    query: { v: version },
  })
}

function clipThumbnailUrl(clipId: string, version?: string): string {
  return apiUrl("getClipThumbnail", { path: { clipId }, query: { v: version } })
}

function ClipPlayer(props: ClipPlayerProps) {
  const screenshotKey = () =>
    props.playbackContentType?.startsWith("image/") && props.status === "ready"
      ? `${props.clipId}:${props.sourceVersion}`
      : null
  return (
    <Show
      when={screenshotKey()}
      keyed
      fallback={<VideoClipPlayer {...props} />}
    >
      <ScreenshotPlayer {...props} />
    </Show>
  )
}

function ScreenshotPlayer(input: ClipPlayerProps) {
  const props = merge({ maxDisplayHeight: "70dvh" }, input)
  const [naturalRatio, setNaturalRatio] = createSignal(1)
  // Nothing in a viewer scrolls under a screenshot, so the wheel zooms.
  const view = useImageZoom(undefined, { plainWheel: true })
  const ratio = () => props.aspectRatio ?? naturalRatio()
  const [failed, setFailed] = createSignal(false)
  return (
    <div
      class={cn(
        "group/shot relative mx-auto w-full overflow-hidden bg-black",
        props.class,
      )}
      style={{
        "aspect-ratio": ratio(),
        "max-height": props.maxDisplayHeight,
        "max-width":
          props.maxDisplayHeight === "100%"
            ? undefined
            : `min(100%, calc(${props.maxDisplayHeight} * ${ratio()}))`,
      }}
    >
      <Show
        when={!failed()}
        fallback={
          <p role="alert" class="p-4 text-white">
            {t("Couldn't load screenshot")}
          </p>
        }
      >
        <div
          ref={view.viewportRef}
          // Pans of a zoomed screenshot are not swipes between clips.
          data-zoomed={view.zoom() > 1 ? "" : undefined}
          class={cn(
            "absolute inset-0 grid touch-none place-items-center overflow-hidden",
            view.zoom() > 1
              ? "cursor-grab active:cursor-grabbing"
              : "cursor-zoom-in",
          )}
          onDblClick={(event) =>
            view.toggleZoomAt(event.clientX, event.clientY)
          }
          onPointerDown={(event) => view.startPan(event)}
          onPointerMove={(event) => view.movePan(event)}
          onPointerUp={(event) => view.endPan(event)}
          onPointerCancel={(event) => view.endPan(event)}
        >
          <div ref={view.contentRef} class="h-full w-full" style={view.style()}>
            <img
              src={clipSourceFileUrl(
                props.clipId,
                props.sourceVersion ?? undefined,
              )}
              alt={t("Screenshot")}
              class="h-full w-full object-contain"
              draggable={false}
              onLoad={(event) => {
                setNaturalRatio(
                  event.currentTarget.naturalWidth /
                    event.currentTarget.naturalHeight,
                )
                props.onPlayThreshold?.()
              }}
              onError={() => setFailed(true)}
            />
          </div>
        </div>
        {/* Zoom stays findable: it shows on hover, and stays while zoomed. */}
        <div
          class={cn(
            "pointer-events-none absolute inset-x-0 bottom-3 flex justify-center transition-opacity",
            view.zoom() > 1
              ? "opacity-100"
              : "opacity-0 group-hover/shot:opacity-100 has-[:focus-visible]:opacity-100",
          )}
        >
          <div
            class={
              view.zoom() > 1
                ? "pointer-events-auto"
                : "group-hover/shot:pointer-events-auto"
            }
          >
            <ImageZoomControls
              zoom={view.zoom()}
              onChange={view.changeZoom}
              floating
            />
          </div>
        </div>
      </Show>
    </div>
  )
}

function VideoClipPlayer(input: ClipPlayerProps) {
  const props = merge(
    {
      renditions: [],
      durationMs: null,
      encodeProgress: 0,
      encodeStage: null,
      encodeTier: null,
      encodeTierIndex: null,
      encodeTierCount: null,
      failureReason: null,
      canRetry: false,
      retryPending: false,
    },
    input,
  )
  const poster = () =>
    props.thumbnail === undefined
      ? clipThumbnailUrl(props.clipId)
      : (props.thumbnail ?? undefined)

  // Poster shown while the clip has no playable media yet (processing/failed).
  const pendingPoster = useImageLoaded(poster)

  // Selection is scoped to the clip: the viewers reuse one ClipPlayer across
  // navigation, and a manual pin — or an automatic fallback — on one clip
  // must not carry over to the next. `pinned` marks a menu choice, which
  // opts that clip out of stall-based downgrades.
  const [selection, setSelection] = createSignal({
    clipId: "",
    name: SOURCE_QUALITY_ID,
    pinned: false,
  })
  const scopedSelection = createMemo(() => {
    const current = selection()
    return current.clipId === props.clipId
      ? current
      : { clipId: props.clipId, name: SOURCE_QUALITY_ID, pinned: false }
  })
  const selectedQualityId = () => scopedSelection().name
  const pinQuality = (name: string) =>
    setSelection({ clipId: props.clipId, name, pinned: true })
  const fallbackQuality = (name: string) =>
    setSelection({ clipId: props.clipId, name, pinned: false })

  // v1 reports the playback type from the upload on, before a source is
  // published (pending, processing, failed uploads); a null `sourceVersion`
  // says there is no source to play yet.
  const remotelyPlayable = () =>
    props.renditions.length > 0 ||
    (Boolean(props.playbackContentType) && props.sourceVersion !== null)

  // Renditions follow the admin ladder's order, which both the quality menu
  // and stall fallback (one step down the list) rely on.
  const sources = createMemo((): RenditionSource[] => [
    {
      name: SOURCE_QUALITY_ID,
      url: clipSourceFileUrl(props.clipId, props.sourceVersion ?? undefined),
      codecs: props.sourceCodecs ?? "",
      contentType: props.playbackContentType ?? "video/mp4",
    },
    ...props.renditions.toSorted(compareRenditions).map((rendition) => ({
      name: rendition.name,
      url: clipRenditionFileUrl(
        props.clipId,
        rendition.name,
        rendition.version,
      ),
      codecs: rendition.codecs,
      contentType: "video/mp4",
    })),
  ])

  const renditionPlayback = createMemo((): RenditionPlayback => ({
    sources: sources(),
    selected: selectedQualityId(),
    pinned: scopedSelection().pinned,
    onFallback: fallbackQuality,
  }))

  const playback = createMemo(() =>
    resolvePlayback(sources(), selectedQualityId()),
  )

  const qualityOptions = createMemo(() =>
    playback().playable.map((source) => {
      if (source.name === SOURCE_QUALITY_ID) {
        return { id: source.name, label: t("Source") }
      }
      const rendition = props.renditions.find(
        (candidate) => candidate.name === source.name,
      )
      return {
        id: source.name,
        label: rendition
          ? renditionQualityLabel(rendition, props.renditions)
          : source.name,
      }
    }),
  )

  const handlePlaybackError = (message: string) => {
    if (props.onPlaybackError) {
      props.onPlaybackError(message)
      return
    }
    toast.error(message, {
      id: `clip-playback-${props.clipId}`,
      duration: 10_000,
    })
  }

  const aspectRatio = () => props.aspectRatio ?? DEFAULT_ASPECT_RATIO

  return (
    <Show
      when={remotelyPlayable()}
      fallback={
        <div
          class={props.class}
          style={{
            "aspect-ratio": aspectRatio(),
            "max-height": props.maxDisplayHeight,
            width: props.maxDisplayHeight
              ? `min(100%, calc(${props.maxDisplayHeight} * ${aspectRatio()}))`
              : undefined,
          }}
        >
          <div class="relative grid size-full place-items-center overflow-hidden text-sm text-white/80">
            <MediaPlaceholder
              seed={props.fallbackSeed ?? props.clipId}
              blurHash={props.thumbnailBlurHash}
              aspectRatio={aspectRatio()}
              class={cn(
                "transition-opacity duration-200 ease-out",
                pendingPoster.loaded() ? "opacity-0" : "opacity-100",
              )}
            />
            <Show when={poster()}>
              {(src) => (
                <img
                  ref={pendingPoster.ref}
                  src={src()}
                  alt=""
                  aria-hidden="true"
                  class="absolute inset-0 size-full object-contain"
                  decoding="async"
                  onLoad={pendingPoster.markLoaded}
                />
              )}
            </Show>
            <div aria-hidden="true" class="absolute inset-0 bg-black/45" />
            <div class="relative z-10 flex w-full max-w-xs flex-col items-center gap-3 px-6 text-center">
              <Show
                when={props.status === "failed"}
                fallback={
                  <>
                    <span class="text-sm font-medium text-white/90">
                      {encodeStageLabel({
                        stage: props.encodeStage,
                        tier: props.encodeTier,
                        tierIndex: props.encodeTierIndex,
                        tierCount: props.encodeTierCount,
                      })}
                      {props.encodeProgress > 0
                        ? ` · ${props.encodeProgress}%`
                        : ""}
                    </span>
                    <QueueProgressBar
                      value={props.encodeProgress}
                      indeterminate={props.encodeProgress <= 0}
                      class="w-full"
                    />
                  </>
                }
              >
                <span class="text-sm text-white/85">
                  {props.failureReason ?? t("Playback unavailable.")}
                </span>
                <Show when={props.canRetry && props.onRetry}>
                  <Button
                    type="button"
                    variant="secondary"
                    size="sm"
                    onClick={() => props.onRetry?.()}
                    disabled={props.retryPending}
                  >
                    <RefreshCwIcon />
                    {props.retryPending ? t("Retrying…") : t("Retry")}
                  </Button>
                </Show>
              </Show>
            </div>
          </div>
        </div>
      }
    >
      <VideoPlayer
        src={sources()[0]?.url ?? ""}
        renditionPlayback={renditionPlayback()}
        poster={poster()}
        posterBlurHash={props.thumbnailBlurHash}
        fallbackSeed={props.fallbackSeed ?? props.clipId}
        aspectRatio={aspectRatio()}
        maxDisplayHeight={props.maxDisplayHeight}
        durationHint={
          props.durationMs !== null && props.durationMs > 0
            ? props.durationMs / 1000
            : undefined
        }
        chromeSize={props.chromeSize}
        class={props.class}
        // A re-trim rebases the clip's timeline under the same id; folding the
        // cut version into the identity turns that swap into a clean "new
        // media" reset instead of resuming the old playhead partway into the
        // new cut. Quality switches share the version and still resume.
        sourceIdentity={`${props.clipId}:${props.sourceVersion ?? ""}`}
        qualityOptions={qualityOptions()}
        selectedQualityId={playback().active?.name ?? selectedQualityId()}
        onSelectQuality={pinQuality}
        onPlayThreshold={props.onPlayThreshold}
        onEnded={props.onEnded}
        onPlaybackError={handlePlaybackError}
        autoPlay={props.autoPlay}
        enableHorizontalSeekShortcuts={props.enableHorizontalSeekShortcuts}
      />
    </Show>
  )
}

function renditionQualityLabel(
  rendition: ClipRenditionRef,
  renditions: readonly ClipRenditionRef[],
): string {
  const label = `${rendition.height}p${rendition.fps}fps`
  if (!hasResolutionFpsTie(rendition, renditions)) return label
  const codec = renditionCodecLabel(rendition.codecs)
  return codec ? `${label} (${codec})` : label
}

function hasResolutionFpsTie(
  rendition: ClipRenditionRef,
  renditions: readonly ClipRenditionRef[],
): boolean {
  return renditions.some(
    (candidate) =>
      candidate.name !== rendition.name &&
      candidate.height === rendition.height &&
      candidate.fps === rendition.fps,
  )
}

function renditionCodecLabel(codecs: string): string | null {
  const videoCodec = codecs
    .split(",")
    .map((codec) => codec.trim().toLowerCase())
    .find((codec) => !codec.startsWith("mp4a."))
  if (!videoCodec) return null
  if (videoCodec.startsWith("avc1.")) return "H.264"
  if (videoCodec.startsWith("hvc1.") || videoCodec.startsWith("hev1.")) {
    return "HEVC"
  }
  if (videoCodec.startsWith("av01.")) return "AV1"
  return videoCodec.toUpperCase()
}

export { ClipPlayer }
