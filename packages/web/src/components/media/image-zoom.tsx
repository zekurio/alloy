import { t } from "@alloy/i18n"
import { Button } from "@alloy/ui/components/button"
import { Slider } from "@alloy/ui/components/slider"
import { cn } from "@alloy/ui/lib/utils"
import { MinusIcon, PlusIcon } from "lucide-react"
import { useState } from "react"

import {
  clampZoom,
  type ImageZoomView,
  useImageZoomInteractions,
} from "./image-zoom-interactions"

export function useImageZoom(
  onPinchStart?: () => void,
  { plainWheel = false }: { plainWheel?: boolean } = {},
) {
  const [view, setView] = useState<ImageZoomView>({
    zoom: 1,
    offset: { x: 0, y: 0 },
  })
  const { zoom, offset } = view
  const { viewportRef, contentRef, zoomAt, startPan, movePan, endPan } =
    useImageZoomInteractions({ view, setView, onPinchStart, plainWheel })
  return {
    zoom,
    changeZoom: (next: number) => {
      setView({ zoom: clampZoom(next), offset: { x: 0, y: 0 } })
    },
    /** Zooms to 2.5× on the point, or back to fit when already zoomed. */
    toggleZoomAt: (clientX: number, clientY: number) => {
      if (zoom > 1) setView({ zoom: 1, offset: { x: 0, y: 0 } })
      else zoomAt(2.5, clientX, clientY)
    },
    viewportRef,
    contentRef,
    style: {
      transform: `translate(${offset.x}px, ${offset.y}px) scale(${zoom})`,
    },
    startPan,
    movePan,
    endPan,
  }
}

export function ImageZoomControls({
  zoom,
  onChange,
  disabled,
  floating = false,
}: {
  zoom: number
  onChange: (zoom: number) => void
  disabled?: boolean
  floating?: boolean
}) {
  return (
    <div
      role="group"
      aria-label={t("Zoom")}
      className={cn(
        "flex shrink-0 items-center gap-1",
        floating &&
          "rounded-full border border-white/15 bg-black px-2 py-1 text-white shadow-lg",
      )}
    >
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={t("Zoom out")}
        disabled={disabled || zoom <= 1}
        onClick={() => onChange(zoom - 0.25)}
      >
        <MinusIcon />
      </Button>
      <div className="w-20 sm:w-24">
        <Slider
          aria-label={t("Zoom")}
          min={1}
          max={4}
          step={0.05}
          value={[zoom]}
          disabled={disabled}
          size="touch"
          onValueChange={(value) =>
            onChange(Array.isArray(value) ? value[0] : value)
          }
        />
      </div>
      <Button
        variant="ghost"
        size="icon-sm"
        aria-label={t("Zoom in")}
        disabled={disabled || zoom >= 4}
        onClick={() => onChange(zoom + 0.25)}
      >
        <PlusIcon />
      </Button>
      <Button
        variant="ghost"
        size="sm"
        className="w-14 px-1 font-mono text-xs tabular-nums"
        aria-label={t("Fit image")}
        title={t("Fit image")}
        disabled={disabled}
        onClick={() => onChange(1)}
      >
        {Math.round(zoom * 100)}%
      </Button>
    </div>
  )
}
