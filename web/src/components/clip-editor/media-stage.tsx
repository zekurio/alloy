import type { JSX } from "@solidjs/web"

import {
  CLIP_MEDIA_BACKGROUND_CLASS,
  CLIP_MEDIA_ROUNDED_CLASS,
} from "@/ui/lib/media-frame"
import { cn } from "@/ui/lib/utils"

export function MediaStage(props: {
  children?: JSX.Element
  class?: string
  aspectRatio?: number
  /**
   * Caps the frame's height (e.g. `"38dvh"`), narrowing it to keep the aspect
   * ratio instead of letterboxing. Without it the frame is width-driven.
   */
  maxHeight?: string
}) {
  const ratio = () =>
    props.aspectRatio && Number.isFinite(props.aspectRatio)
      ? props.aspectRatio
      : 16 / 9
  const frameStyle = (): JSX.CSSProperties => {
    const style: JSX.CSSProperties = { "aspect-ratio": String(ratio()) }
    if (props.maxHeight) {
      style["max-height"] = props.maxHeight
      style.width = `min(100%, calc(${props.maxHeight} * ${ratio()}))`
    }
    return style
  }

  return (
    <div
      class={cn(
        "relative flex w-full items-center justify-center",
        CLIP_MEDIA_BACKGROUND_CLASS,
        CLIP_MEDIA_ROUNDED_CLASS,
        // A capped frame sizes the stage; otherwise the stage reserves the
        // media box up front so the poster doesn't shift the page on load.
        props.maxHeight ? "min-h-0" : "aspect-video",
        "lg:min-h-0 lg:flex-1 lg:aspect-auto",
        props.class,
      )}
    >
      <div
        class="relative w-full max-w-full lg:h-full lg:max-h-full lg:w-auto"
        style={frameStyle()}
      >
        {props.children}
      </div>
    </div>
  )
}

export function mediaAspectRatio(
  width: number | null | undefined,
  height: number | null | undefined,
): number {
  return width && height && width > 0 && height > 0 ? width / height : 16 / 9
}
