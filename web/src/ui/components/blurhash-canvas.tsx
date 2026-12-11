import { createEffect, createMemo, Show } from "solid-js"

import { decodeBlurHash as decodePixels, isBlurHash } from "@/ui/lib/blurhash"
import { cn } from "@/ui/lib/utils"

type DecodedBlurHash = {
  pixels: Uint8ClampedArray
  width: number
  height: number
}

const DEFAULT_DECODE_WIDTH = 20
const DEFAULT_DECODE_HEIGHT = 20
const MAX_CACHE_ENTRIES = 256

const cache = new Map<string, DecodedBlurHash>()

function cacheKey(hash: string, width: number, height: number): string {
  return `${hash}:${width}x${height}`
}

function rememberDecoded(key: string, decoded: DecodedBlurHash): void {
  if (cache.has(key)) cache.delete(key)
  cache.set(key, decoded)
  if (cache.size <= MAX_CACHE_ENTRIES) return
  const oldest = cache.keys().next().value
  if (oldest !== undefined) cache.delete(oldest)
}

function decodeBlurHash(
  hash: string,
  width: number,
  height: number,
): DecodedBlurHash {
  const key = cacheKey(hash, width, height)
  const cached = cache.get(key)
  if (cached) {
    rememberDecoded(key, cached)
    return cached
  }

  const decoded = {
    pixels: decodePixels(hash, width, height),
    width,
    height,
  }
  rememberDecoded(key, decoded)
  return decoded
}

export function BlurHashCanvas(props: {
  hash: string | null | undefined
  class?: string
  /**
   * Known aspect ratio of the media the hash was sampled from. When set, the
   * canvas letterboxes like the media (object-contain) instead of stretching
   * over the frame, so the placeholder keeps the media's shape.
   */
  aspectRatio?: number
}) {
  let canvas: HTMLCanvasElement | undefined
  const contained = () =>
    props.aspectRatio !== undefined && props.aspectRatio > 0
  const size = createMemo(
    () => decodeSize(contained() ? props.aspectRatio : undefined),
    { equals: (a, b) => a.width === b.width && a.height === b.height },
  )
  const validHash = () =>
    props.hash && isBlurHash(props.hash) ? props.hash : null

  createEffect(
    () => ({ hash: validHash(), size: size() }),
    ({ hash, size: { width, height } }) => {
      if (!canvas || !hash) return
      const decoded = decodeBlurHash(hash, width, height)
      const context = canvas.getContext("2d")
      if (!context) return
      canvas.width = decoded.width
      canvas.height = decoded.height
      const imageData = context.createImageData(decoded.width, decoded.height)
      imageData.data.set(decoded.pixels)
      context.putImageData(imageData, 0, 0)
    },
  )

  return (
    <Show when={validHash()}>
      <canvas
        ref={(element) => (canvas = element)}
        width={size().width}
        height={size().height}
        aria-hidden="true"
        class={cn(
          "pointer-events-none absolute inset-0 size-full",
          contained() && "object-contain",
          props.class,
        )}
      />
    </Show>
  )
}

function decodeSize(aspectRatio: number | undefined) {
  if (!aspectRatio || !Number.isFinite(aspectRatio)) {
    return { width: DEFAULT_DECODE_WIDTH, height: DEFAULT_DECODE_HEIGHT }
  }
  // Match the decode buffer's shape to the media so object-contain letterboxes
  // it exactly like the poster and video do.
  if (aspectRatio >= 1) {
    return {
      width: DEFAULT_DECODE_WIDTH,
      height: Math.max(1, Math.round(DEFAULT_DECODE_WIDTH / aspectRatio)),
    }
  }
  return {
    width: Math.max(1, Math.round(DEFAULT_DECODE_HEIGHT * aspectRatio)),
    height: DEFAULT_DECODE_HEIGHT,
  }
}
