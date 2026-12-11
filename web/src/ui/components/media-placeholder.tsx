import { BlurHashCanvas } from "@/ui/components/blurhash-canvas"
import { blurHashAverageColor } from "@/ui/lib/blurhash"
import { pastelMediaGradient } from "@/ui/lib/pastel"
import { cn } from "@/ui/lib/utils"

export function MediaPlaceholder(props: {
  seed: string | number
  blurHash?: string | null
  /**
   * Known media aspect ratio. When set, the blurhash letterboxes to that
   * shape over the gradient backdrop instead of stretching across a frame
   * that may not match the media.
   */
  aspectRatio?: number
  class?: string
}) {
  const background = () =>
    (props.blurHash ? blurHashAverageColor(props.blurHash) : null) ??
    pastelMediaGradient(props.seed)

  return (
    <div
      aria-hidden="true"
      class={cn("absolute inset-0", props.class)}
      style={{ background: background() }}
    >
      <BlurHashCanvas hash={props.blurHash} aspectRatio={props.aspectRatio} />
    </div>
  )
}
