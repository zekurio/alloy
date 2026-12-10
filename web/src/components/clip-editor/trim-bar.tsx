import { t } from "@alloy/i18n"
import { createSignal, Show } from "solid-js"

import {
  WaveformCanvas,
  WaveformStatus,
} from "@/components/media/waveform-canvas"
import { formatTrimMs } from "@/lib/media-time"
import type { MediaWaveformState } from "@/lib/media-waveform"
import { cn } from "@/ui/lib/utils"

import { TrimHandle, trimNudgeMs } from "./trim-handle"
import type { TrimPlayback } from "./use-trim-playback"

const TRIM_DRAG_THRESHOLD_PX = 4

type DragState =
  | { pointerId: number; mode: "seek" }
  | {
      pointerId: number
      mode: "pending-start" | "pending-end"
      seekMs: number
      startClientX: number
      startClientY: number
    }
  | { pointerId: number; mode: "start" | "end" }
  | {
      pointerId: number
      mode: "pending-move"
      grabOffsetMs: number
      seekMs: number
      startClientX: number
      startClientY: number
    }
  | { pointerId: number; mode: "move"; grabOffsetMs: number }

type PendingTrimDrag = Extract<
  DragState,
  { mode: "pending-start" | "pending-end" | "pending-move" }
>

type TrackPointerEvent = PointerEvent & { currentTarget: HTMLDivElement }

function isPendingTrimDrag(drag: DragState): drag is PendingTrimDrag {
  return (
    drag.mode === "pending-start" ||
    drag.mode === "pending-end" ||
    drag.mode === "pending-move"
  )
}

function movedPastTrimThreshold(
  drag: PendingTrimDrag,
  clientX: number,
  clientY: number,
): boolean {
  return (
    Math.hypot(clientX - drag.startClientX, clientY - drag.startClientY) >=
    TRIM_DRAG_THRESHOLD_PX
  )
}

/**
 * Simple single-range trimmer for the publish screen: an audio waveform for
 * the whole capture with one kept range styled like a selected clip block.
 * Dragging the block slides the trim window; dragging either edge resizes it.
 * Material outside the range stays visible but dimmed. Clicking or dragging
 * the strip scrubs the playhead.
 */
export function TrimBar(props: {
  waveform: MediaWaveformState
  playback: TrimPlayback
}) {
  const durationMs = () => props.playback.durationMs()
  const startMs = () => props.playback.trim().startMs
  const endMs = () => props.playback.trim().endMs
  const onSeek = (sourceMs: number) => {
    props.playback.player()?.pause()
    props.playback.seek(sourceMs)
  }
  let track: HTMLDivElement | undefined
  // Per-pointer drag bookkeeping stays out of reactive state; only whether
  // a drag is on (for the cursor) renders.
  let drag: DragState | null = null
  const [dragging, setDragging] = createSignal(false)
  const ready = () => durationMs() > 0

  const sourceMsFromClientX = (clientX: number): number => {
    const rect = track?.getBoundingClientRect()
    if (!rect || !ready()) return 0
    const pct = Math.min(1, Math.max(0, (clientX - rect.left) / rect.width))
    return pct * durationMs()
  }

  const applyDrag = (next: DragState, clientX: number, clientY: number) => {
    const sourceMs = sourceMsFromClientX(clientX)
    if (next.mode === "seek") onSeek(sourceMs)
    else if (isPendingTrimDrag(next)) {
      if (!movedPastTrimThreshold(next, clientX, clientY)) return
      const activeDrag: DragState =
        next.mode === "pending-move"
          ? {
              pointerId: next.pointerId,
              mode: "move",
              grabOffsetMs: next.grabOffsetMs,
            }
          : {
              pointerId: next.pointerId,
              mode: next.mode === "pending-start" ? "start" : "end",
            }
      drag = activeDrag
      applyDrag(activeDrag, clientX, clientY)
    } else if (next.mode === "start")
      props.playback.handleTrimStartChange(sourceMs)
    else if (next.mode === "end") props.playback.handleTrimEndChange(sourceMs)
    else if (next.mode === "move")
      props.playback.handleTrimMove(sourceMs - next.grabOffsetMs)
  }

  const onPointerDown = (e: TrackPointerEvent) => {
    if (!ready() || e.button !== 0) return
    if (!(e.target instanceof Element)) return
    const target = e.target
    const handleEl = target.closest<HTMLElement>("[data-trim-handle]")
    const next: DragState = handleEl
      ? {
          pointerId: e.pointerId,
          mode:
            handleEl.dataset.trimHandle === "start"
              ? "pending-start"
              : "pending-end",
          seekMs: handleEl.dataset.trimHandle === "start" ? startMs() : endMs(),
          startClientX: e.clientX,
          startClientY: e.clientY,
        }
      : target.closest("[data-trim-move]")
        ? {
            pointerId: e.pointerId,
            mode: "pending-move",
            // Keep the grabbed spot under the pointer instead of snapping
            // the window start to it.
            grabOffsetMs: sourceMsFromClientX(e.clientX) - startMs(),
            seekMs: sourceMsFromClientX(e.clientX),
            startClientX: e.clientX,
            startClientY: e.clientY,
          }
        : { pointerId: e.pointerId, mode: "seek" }
    e.currentTarget.setPointerCapture(e.pointerId)
    drag = next
    setDragging(true)
    // Seeks apply immediately; handle and move drags only react to movement
    // so grabbing never nudges the window by the grab offset.
    if (next.mode === "seek") applyDrag(next, e.clientX, e.clientY)
  }

  const onPointerMove = (e: TrackPointerEvent) => {
    if (!drag || drag.pointerId !== e.pointerId) return
    applyDrag(drag, e.clientX, e.clientY)
  }

  const finishPointer = (e: TrackPointerEvent, cancelled = false) => {
    const current = drag
    if (!current || current.pointerId !== e.pointerId) return
    if (e.currentTarget.hasPointerCapture(e.pointerId)) {
      e.currentTarget.releasePointerCapture(e.pointerId)
    }
    drag = null
    setDragging(false)
    if (!cancelled && isPendingTrimDrag(current)) onSeek(current.seekMs)
  }

  const handleKeyDown =
    (edge: "start" | "end" | "move") => (e: KeyboardEvent) => {
      if (!ready()) return
      const deltaMs = trimNudgeMs(e)
      if (deltaMs === null) return
      e.preventDefault()
      e.stopPropagation()
      if (edge === "start")
        props.playback.handleTrimStartChange(startMs() + deltaMs)
      else if (edge === "end")
        props.playback.handleTrimEndChange(endMs() + deltaMs)
      else props.playback.handleTrimMove(startMs() + deltaMs)
    }

  const startPct = () => (ready() ? (startMs() / durationMs()) * 100 : 0)
  const endPct = () => (ready() ? (endMs() / durationMs()) * 100 : 100)

  return (
    <div
      ref={(element) => (track = element)}
      class={cn(
        "relative h-20 touch-none select-none",
        ready() && (dragging() ? "cursor-grabbing" : "cursor-pointer"),
      )}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={(e) => finishPointer(e)}
      onPointerCancel={(e) => finishPointer(e, true)}
    >
      <div class="bg-surface-raised absolute inset-x-0 top-4 bottom-0 overflow-hidden rounded-md">
        <WaveformCanvas
          peaks={props.waveform.peaks}
          durationMs={durationMs()}
          status={props.waveform.status}
        />
        <WaveformStatus status={props.waveform.status} />
        {/* Cut-away material outside the kept range stays visible, dimmed
            toward the sunken surface so it reads as excluded on either theme,
            while the handles can always be dragged back out to recover it. */}
        <div
          aria-hidden="true"
          class="bg-surface-sunken/65 absolute inset-y-0 left-0"
          style={{ width: `${startPct()}%` }}
        />
        <div
          aria-hidden="true"
          class="bg-surface-sunken/65 absolute inset-y-0 right-0"
          style={{ width: `${Math.max(0, 100 - endPct())}%` }}
        />
      </div>

      {/* Kept range: a selected clip block over the full source strip. */}
      <div
        data-trim-move=""
        class={cn(
          "border-accent absolute inset-y-0 z-10 overflow-hidden rounded-md border-2",
          dragging() ? "cursor-grabbing" : "cursor-grab",
        )}
        style={{
          left: `${startPct()}%`,
          width: `${Math.max(0, endPct() - startPct())}%`,
        }}
      >
        <div
          role="slider"
          aria-label={t("Move trim window")}
          aria-valuemin={0}
          aria-valuemax={Math.round(
            Math.max(0, durationMs() - (endMs() - startMs())) / 1000,
          )}
          aria-valuenow={Math.round(startMs() / 1000)}
          aria-valuetext={`${formatTrimMs(startMs())} - ${formatTrimMs(endMs())}`}
          tabindex={0}
          onKeyDown={handleKeyDown("move")}
          class="bg-accent text-accent-foreground focus-visible:ring-ring flex h-4 items-center gap-1 px-4 text-[10px] leading-none font-semibold focus-visible:ring-2 focus-visible:outline-none"
        >
          <span class="truncate">{t("Trim selection")}</span>
          <span class="ml-auto shrink-0 tabular-nums opacity-80">
            {formatTrimMs(endMs() - startMs())}
          </span>
        </div>
        <TrimHandle
          edge="start"
          valueMs={startMs()}
          durationMs={durationMs()}
          variant="bar"
          onKeyDown={handleKeyDown("start")}
        />
        <TrimHandle
          edge="end"
          valueMs={endMs()}
          durationMs={durationMs()}
          variant="bar"
          onKeyDown={handleKeyDown("end")}
        />
      </div>

      <Show when={ready()}>
        <TrimPlayhead
          currentMs={props.playback.currentMs()}
          durationMs={durationMs()}
        />
      </Show>
    </div>
  )
}

/**
 * The playhead. Only its `left` follows the per-frame position, so playback
 * touches one style property instead of the strip.
 */
function TrimPlayhead(props: { currentMs: number; durationMs: number }) {
  return (
    <div
      aria-hidden="true"
      class="pointer-events-none absolute -inset-y-1 z-30"
      style={{
        left: `${Math.min(100, Math.max(0, (props.currentMs / props.durationMs) * 100))}%`,
      }}
    >
      <div class="bg-foreground absolute inset-y-0 w-0.5 -translate-x-1/2 rounded-full shadow-[0_0_4px_rgba(0,0,0,0.6)]" />
      <div class="bg-foreground absolute -top-1 size-2.5 -translate-x-1/2 rounded-full shadow-[0_0_4px_rgba(0,0,0,0.6)]" />
    </div>
  )
}
