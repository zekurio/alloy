import { t } from "@alloy/i18n"
import type { JSX } from "@solidjs/web"
import { createSignal } from "solid-js"

import { Button } from "@/ui/components/button"
import { Slider } from "@/ui/components/slider"
import { MinusIcon, PlusIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

import {
  clampZoom,
  type ImageZoomView,
  useImageZoomInteractions,
} from "./image-zoom-interactions"

/**
 * Zoom and pan for an image viewer. Put `viewportRef` on the clipping box
 * (it takes the wheel and pinch) and `contentRef` plus `style()` on the box
 * that scales; wire `startPan`/`movePan`/`endPan` to the viewport's pointer
 * events. `zoom` and `style` are accessors.
 */
export function useImageZoom(
  onPinchStart?: () => void,
  options: { plainWheel?: boolean } = {},
) {
  const [view, setView] = createSignal<ImageZoomView>({
    zoom: 1,
    offset: { x: 0, y: 0 },
  })
  const interactions = useImageZoomInteractions({
    view,
    setView,
    onPinchStart,
    plainWheel: options.plainWheel ?? false,
  })
  const zoom = () => view().zoom
  return {
    zoom,
    changeZoom: (next: number) => {
      setView({ zoom: clampZoom(next), offset: { x: 0, y: 0 } })
    },
    /** Zooms to 2.5× on the point, or back to fit when already zoomed. */
    toggleZoomAt: (clientX: number, clientY: number) => {
      if (zoom() > 1) setView({ zoom: 1, offset: { x: 0, y: 0 } })
      else interactions.zoomAt(2.5, clientX, clientY)
    },
    viewportRef: interactions.viewportRef,
    contentRef: interactions.contentRef,
    style: (): JSX.CSSProperties => {
      const { zoom: scale, offset } = view()
      return {
        transform: `translate(${offset.x}px, ${offset.y}px) scale(${scale})`,
      }
    },
    startPan: interactions.startPan,
    movePan: interactions.movePan,
    endPan: interactions.endPan,
  }
}

export function ImageZoomControls(props: {
  zoom: number
  onChange: (zoom: number) => void
  disabled?: boolean
  floating?: boolean
}) {
  return (
    <div
      role="group"
      aria-label={t("Zoom")}
      class={cn(
        "flex shrink-0 items-center gap-1",
        props.floating &&
          "rounded-full border border-white/15 bg-black px-2 py-1 text-white shadow-lg",
      )}
    >
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={t("Zoom out")}
        disabled={props.disabled || props.zoom <= 1}
        onClick={() => props.onChange(props.zoom - 0.25)}
      >
        <MinusIcon />
      </Button>
      <div class="w-20 sm:w-24">
        <Slider
          aria-label={t("Zoom")}
          min={1}
          max={4}
          step={0.05}
          value={[props.zoom]}
          disabled={props.disabled}
          size="touch"
          onValueChange={(value: number | number[]) =>
            props.onChange(Array.isArray(value) ? (value[0] ?? 1) : value)
          }
        />
      </div>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={t("Zoom in")}
        disabled={props.disabled || props.zoom >= 4}
        onClick={() => props.onChange(props.zoom + 0.25)}
      >
        <PlusIcon />
      </Button>
      <Button
        variant="ghost"
        size="sm"
        class="w-14 px-1 font-mono text-xs tabular-nums"
        aria-label={t("Fit image")}
        title={t("Fit image")}
        disabled={props.disabled}
        onClick={() => props.onChange(1)}
      >
        {Math.round(props.zoom * 100)}%
      </Button>
    </div>
  )
}
