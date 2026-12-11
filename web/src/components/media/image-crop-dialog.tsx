import { t } from "@alloy/i18n"
import {
  createEffect,
  createMemo,
  createSignal,
  onCleanup,
  onSettled,
  Show,
} from "solid-js"

import { errorMessage } from "@/lib/error-message"
import { createObjectUrl, revokeObjectUrl } from "@/lib/object-url"
import { Button } from "@/ui/components/button"
import { Callout } from "@/ui/components/callout"
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/ui/components/dialog"
import { FeedbackButton } from "@/ui/components/feedback-button"
import { Slider } from "@/ui/components/slider"
import { CircleAlertIcon, ImageIcon, MinusIcon, PlusIcon } from "@/ui/icons"
import { canvasBlurHash } from "@/ui/lib/blurhash-encode"
import { cn } from "@/ui/lib/utils"

import {
  canvasToBlob,
  clamp,
  clampImageOffset,
  CROP_CONFIG,
  type CropMode,
  type DragState,
  fallbackStageSize,
  getCropFrame,
  getImageBox,
  getImagePlacement,
  getLiveCropGeometry,
  getMinimumZoom,
  isCropCovered,
  type LoadedImage,
  loadImage,
  MAX_PREVIEW_ZOOM,
  type Point,
  pointsEqual,
  preferredOutputType,
  readElementSize,
} from "./image-crop-utils"

export interface ImageCropResult {
  blob: Blob
  /** Populated when the canvas can be sampled; null on capture failure. */
  blurHash: string | null
}

/** A load result, for the object URL (one per open session) it came from. */
type CropSource =
  | { url: string; image: LoadedImage; error: null }
  | { url: string; image: null; error: string }

/** Zoom and pan; a null zoom fits the image to the crop until changed. */
type CropView = {
  url: string | null
  zoom: number | null
  offset: Point
}

type StagePointerEvent = PointerEvent & { currentTarget: HTMLDivElement }

const INITIAL_VIEW: CropView = {
  url: null,
  zoom: null,
  offset: { x: 0, y: 0 },
}

export function ImageCropDialog(props: {
  file: File | null
  mode: CropMode
  open: boolean
  /** The caller's own work after `onApply`, e.g. an upload. */
  applying: boolean
  onApply: (result: ImageCropResult) => Promise<void>
  onOpenChange: (open: boolean) => void
}) {
  const config = () => CROP_CONFIG[props.mode]
  let stage: HTMLDivElement | undefined
  let stageObserver: ResizeObserver | undefined
  // Pan bookkeeping changes on every pointer event and never renders.
  let drag: DragState | null = null
  // Loaded images and the view belong to the file they were made for, so a
  // new file starts fresh without resetting anything.
  const [source, setSource] = createSignal<CropSource | null>(null)
  const [storedView, setView] = createSignal<CropView>(INITIAL_VIEW)
  const [stageSize, setStageSize] = createSignal(
    { height: 0, width: 0 },
    { equals: (a, b) => a.height === b.height && a.width === b.width },
  )
  const [applyPending, setApplyPending] = createSignal(false)
  const [applyError, setApplyError] = createSignal<{
    file: File
    error: unknown
  } | null>(null)

  // Each open session reads the file through its own object URL, revoked
  // when the dialog closes or the file changes. Loaded images and the view
  // belong to the URL they were made for, so reopening, even with the same
  // file, starts fresh without resetting anything.
  const sessionUrl = createMemo(() => {
    const file = props.file
    if (!props.open || !file) return null
    const url = createObjectUrl(file, "crop source")
    onCleanup(() => revokeObjectUrl(url, "crop source"))
    return url ?? ""
  })
  const current = createMemo((): CropSource | null => {
    const url = sessionUrl()
    if (url === null) return null
    if (url === "") {
      return { url, image: null, error: t("Couldn't load image") }
    }
    const entry = source()
    return entry?.url === url ? entry : null
  })
  const loadedImage = () => current()?.image ?? null
  const view = () =>
    storedView().url !== null && storedView().url === sessionUrl()
      ? storedView()
      : INITIAL_VIEW
  const stageReady = () => stageSize().width > 0 && stageSize().height > 0
  const cropReady = () => !!loadedImage() && stageReady()
  const effectiveStageSize = createMemo(() =>
    stageReady() ? stageSize() : fallbackStageSize(props.mode),
  )
  const containedImageBox = createMemo(() => {
    const image = loadedImage()
    if (!image) return null
    return getImageBox(image, effectiveStageSize(), 1)
  })
  const cropFrame = createMemo(() =>
    getCropFrame(
      effectiveStageSize(),
      config().aspect,
      props.mode,
      containedImageBox(),
    ),
  )
  const minimumZoom = createMemo(() =>
    getMinimumZoom(props.mode, containedImageBox(), cropFrame()),
  )
  const zoom = createMemo(() =>
    clamp(view().zoom ?? minimumZoom(), minimumZoom(), MAX_PREVIEW_ZOOM),
  )

  createEffect(sessionUrl, (url) => {
    if (!url) return
    let active = true
    loadImage(url).then(
      (element) => {
        if (!active) return
        setSource({
          url,
          image: {
            element,
            height: element.naturalHeight,
            src: url,
            width: element.naturalWidth,
          },
          error: null,
        })
      },
      (cause: unknown) => {
        if (!active) return
        setSource({
          url,
          image: null,
          error: errorMessage(cause, t("Couldn't load image")),
        })
      },
    )
    return () => {
      active = false
    }
  })

  // Stores the stage's layout size when it changed. clientWidth ignores the
  // dialog's open transform, which would skew a bounding-rect measure.
  const measureStage = () => {
    const nextSize = readElementSize(stage ?? null)
    if (nextSize) setStageSize(nextSize)
    return nextSize
  }

  // The stage mounts with the dialog's popup; the observer measures it once
  // it is laid out and follows later changes.
  onSettled(() => {
    stageObserver = new ResizeObserver(() => measureStage())
    if (stage) stageObserver.observe(stage)
    return () => {
      stageObserver?.disconnect()
      stageObserver = undefined
    }
  })
  const setStageElement = (node: HTMLDivElement) => {
    if (stage) stageObserver?.unobserve(stage)
    stage = node
    stageObserver?.observe(node)
  }

  const imageBox = createMemo(() => {
    const image = loadedImage()
    if (!image) return null
    return getImageBox(image, effectiveStageSize(), zoom())
  })

  const offset = createMemo(() => {
    const box = imageBox()
    const stored = view().offset
    if (!box) return { x: 0, y: 0 }
    const next = clampImageOffset(stored, cropFrame(), box)
    return pointsEqual(stored, next) ? stored : next
  })

  const busy = () => props.applying || applyPending()
  const controlsDisabled = () => !cropReady() || busy()
  const actionError = () => {
    const sourceError = current()?.error
    if (sourceError) return sourceError
    const failure = applyError()
    return failure && failure.file === props.file
      ? errorMessage(failure.error, t("Couldn't crop image"))
      : null
  }

  // Cropping is local; a failed upload must surface rather than pause the
  // dialog, which can't close while applying.
  async function applyCrop(file: File, image: LoadedImage) {
    const renderedStageSize = readElementSize(stage ?? null) ?? stageSize()
    const { cropFrame: renderedCropFrame, imageBox: renderedImageBox } =
      getLiveCropGeometry(
        image,
        renderedStageSize,
        config(),
        props.mode,
        zoom(),
      )
    const placement = getImagePlacement(
      renderedStageSize,
      renderedImageBox,
      offset(),
    )
    const cropLeft = renderedCropFrame.x - placement.left
    const cropTop = renderedCropFrame.y - placement.top
    const scaleX = image.width / renderedImageBox.width
    const scaleY = image.height / renderedImageBox.height
    const { outputWidth, outputHeight } = config()
    const canvas = document.createElement("canvas")
    canvas.width = outputWidth
    canvas.height = outputHeight

    const context = canvas.getContext("2d")
    if (!context) throw new Error("Image cropping is not supported")

    context.imageSmoothingEnabled = true
    context.imageSmoothingQuality = "high"
    context.drawImage(
      image.element,
      cropLeft * scaleX,
      cropTop * scaleY,
      renderedCropFrame.width * scaleX,
      renderedCropFrame.height * scaleY,
      0,
      0,
      outputWidth,
      outputHeight,
    )

    const blurHash = safeCanvasBlurHash(canvas)
    const blob = await canvasToBlob(canvas, preferredOutputType(file.type))
    await props.onApply({ blob, blurHash })
  }

  function setViewFor(next: Omit<CropView, "url">) {
    setView({ url: sessionUrl(), ...next })
  }

  function handlePointerDown(event: StagePointerEvent) {
    if (!cropReady() || props.applying) return

    measureStage()
    event.currentTarget.setPointerCapture(event.pointerId)
    drag = {
      origin: { x: event.clientX, y: event.clientY },
      pointerId: event.pointerId,
      startOffset: offset(),
    }
  }

  function handlePointerMove(event: StagePointerEvent) {
    const image = loadedImage()
    if (!drag || drag.pointerId !== event.pointerId || !image) return

    const liveStageSize = measureStage() ?? effectiveStageSize()
    const { cropFrame: liveCropFrame, imageBox: liveImageBox } =
      getLiveCropGeometry(image, liveStageSize, config(), props.mode, zoom())
    setViewFor({
      zoom: zoom(),
      offset: clampImageOffset(
        {
          x: drag.startOffset.x + event.clientX - drag.origin.x,
          y: drag.startOffset.y + event.clientY - drag.origin.y,
        },
        liveCropFrame,
        liveImageBox,
      ),
    })
  }

  function finishDrag(event: StagePointerEvent) {
    if (!drag || drag.pointerId !== event.pointerId) return

    drag = null
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId)
    }
  }

  function handleApplyClick() {
    const file = props.file
    const image = loadedImage()
    if (!file || !image || !cropReady() || applyPending()) return
    setApplyPending(true)
    setApplyError(null)
    applyCrop(file, image).then(
      () => setApplyPending(false),
      (error: unknown) => {
        setApplyError({ file, error })
        setApplyPending(false)
      },
    )
  }

  function handleZoomChange(value: number | number[]) {
    const image = loadedImage()
    if (!image) return
    const rawZoom = Array.isArray(value) ? (value[0] ?? 1) : value
    const nextZoom = clamp(rawZoom, minimumZoom(), MAX_PREVIEW_ZOOM)
    const liveStageSize = readElementSize(stage ?? null) ?? effectiveStageSize()
    const { cropFrame: liveCropFrame, imageBox: liveImageBox } =
      getLiveCropGeometry(image, liveStageSize, config(), props.mode, nextZoom)

    setViewFor({
      zoom: nextZoom,
      offset: clampImageOffset(offset(), liveCropFrame, liveImageBox),
    })
  }

  const imagePlacement = createMemo(() => {
    const box = imageBox()
    return cropReady() && box
      ? getImagePlacement(effectiveStageSize(), box, offset())
      : null
  })
  const cropCovered = () => {
    const placement = imagePlacement()
    return cropReady() && placement
      ? isCropCovered(cropFrame(), placement)
      : false
  }
  const applyDisabled = () => !cropCovered() || busy()

  const handleOpenChange = (next: boolean, details?: { cancel(): void }) => {
    // Closing mid-apply would drop the result, including a failure the dialog
    // still has to show. Cancelling clears a failure, so a reopen starts clean.
    if (!next && busy()) {
      details?.cancel()
      return
    }
    if (!next) setApplyError(null)
    props.onOpenChange(next)
  }

  return (
    <Dialog open={props.open} onOpenChange={handleOpenChange}>
      {/* Rendered at the body: callers sit inside forms (the game editor),
          and a dialog rendered in place would join that form. */}
      <DialogContent
        container={document.body}
        variant="secondary"
        class="flex max-h-[calc(100vh-24px)] w-[min(640px,calc(100vw-24px))] max-w-none flex-col"
      >
        <DialogHeader>
          <DialogTitle>{config().label}</DialogTitle>
        </DialogHeader>

        <DialogBody class="flex min-h-0 flex-col gap-6 py-6">
          <div
            class={cn(
              "relative mx-auto w-full max-w-[560px] overflow-hidden rounded-md bg-surface-sunken",
              config().stageClass,
            )}
            ref={setStageElement}
          >
            <Show
              when={cropReady() && imagePlacement() ? loadedImage() : null}
              fallback={
                <div class="bg-surface-sunken text-foreground-faint absolute inset-0 grid place-items-center">
                  <ImageIcon class="size-8" />
                </div>
              }
            >
              {(image) => (
                <div
                  role="application"
                  aria-label={t("Drag image to reposition crop")}
                  class="absolute inset-0 cursor-grab touch-none overflow-hidden active:cursor-grabbing"
                  onPointerDown={handlePointerDown}
                  onPointerMove={handlePointerMove}
                  onPointerUp={finishDrag}
                  onPointerCancel={finishDrag}
                >
                  <img
                    alt=""
                    draggable={false}
                    src={image().src}
                    class="pointer-events-none absolute max-w-none opacity-45 select-none"
                    style={{
                      height: `${imagePlacement()?.height ?? 0}px`,
                      left: `${imagePlacement()?.left ?? 0}px`,
                      top: `${imagePlacement()?.top ?? 0}px`,
                      width: `${imagePlacement()?.width ?? 0}px`,
                    }}
                  />
                  <div
                    class="ring-accent pointer-events-none absolute overflow-hidden ring-3 ring-inset"
                    style={{
                      height: `${cropFrame().height}px`,
                      left: `${cropFrame().x}px`,
                      top: `${cropFrame().y}px`,
                      width: `${cropFrame().width}px`,
                    }}
                  >
                    <img
                      alt=""
                      draggable={false}
                      src={image().src}
                      class="pointer-events-none absolute max-w-none select-none"
                      style={{
                        height: `${imagePlacement()?.height ?? 0}px`,
                        left: `${(imagePlacement()?.left ?? 0) - cropFrame().x}px`,
                        top: `${(imagePlacement()?.top ?? 0) - cropFrame().y}px`,
                        width: `${imagePlacement()?.width ?? 0}px`,
                      }}
                    />
                  </div>
                </div>
              )}
            </Show>
          </div>

          <div class="flex items-center gap-3">
            <MinusIcon class="text-foreground-faint size-4 shrink-0" />
            <Slider
              aria-label={t("Zoom")}
              min={minimumZoom()}
              max={MAX_PREVIEW_ZOOM}
              step={0.01}
              value={zoom()}
              onValueChange={handleZoomChange}
              disabled={controlsDisabled()}
            />
            <PlusIcon class="text-foreground-faint size-4 shrink-0" />
          </div>
          <Show when={actionError()}>
            {(message) => (
              <Callout tone="destructive" class="text-xs">
                <CircleAlertIcon />
                <span>{message()}</span>
              </Callout>
            )}
          </Show>
        </DialogBody>

        <DialogFooter>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => handleOpenChange(false)}
            disabled={busy()}
          >
            {t("Cancel")}
          </Button>
          <FeedbackButton
            type="button"
            variant="primary"
            size="sm"
            onClick={handleApplyClick}
            disabled={applyDisabled()}
            state={busy() ? "pending" : actionError() ? "error" : "idle"}
            pendingLabel={t("Applying...")}
            errorLabel={t("Try again")}
          >
            {t("Apply")}
          </FeedbackButton>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function safeCanvasBlurHash(canvas: HTMLCanvasElement): string | null {
  try {
    return canvasBlurHash(canvas)
  } catch {
    return null
  }
}
