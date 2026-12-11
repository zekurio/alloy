import { onSettled, type Accessor } from "solid-js"

type ImageZoomOffset = { x: number; y: number }

/** Zoom and pan change together, so they live in one state. */
export type ImageZoomView = { zoom: number; offset: ImageZoomOffset }

type Gesture = { distance: number; zoom: number }
type Drag = { id: number; x: number; y: number; offset: ImageZoomOffset }

type PanPointerEvent = PointerEvent & { currentTarget: HTMLElement }

type ZoomState = {
  view: Accessor<ImageZoomView>
  setView: (next: ImageZoomView) => void
  onPinchStart?: () => void
  /** The wheel zooms without Ctrl, for a viewer with nothing to scroll. */
  plainWheel?: boolean
}

/**
 * Wheel, pinch and pan for a zoomable image. `viewportRef` and `contentRef`
 * are ref callbacks: the viewport takes the wheel and touch listeners, the
 * content is what scales.
 */
export function useImageZoomInteractions(state: ZoomState) {
  let viewport: HTMLDivElement | undefined
  let content: HTMLDivElement | undefined
  // Gesture bookkeeping changes on every event and never renders.
  let pinching = false
  let gesture: Gesture | null = null
  let drag: Drag | null = null

  const zoomAt = (next: number, clientX: number, clientY: number) => {
    if (!viewport || !content) return
    const { zoom, offset } = state.view()
    state.setView(
      zoomAtPoint(viewport, content, zoom, offset, next, clientX, clientY),
    )
  }

  const wheel = (event: WheelEvent) => {
    if (!event.ctrlKey && !state.plainWheel) return
    event.preventDefault()
    // A trackpad pinch arrives as Ctrl+wheel in small steps; a mouse wheel
    // notch is ~100px, so it gets a gentler rate (about 1.2× a notch).
    const rate = event.ctrlKey ? 0.01 : 0.002
    zoomAt(
      state.view().zoom * Math.exp(-event.deltaY * rate),
      event.clientX,
      event.clientY,
    )
  }
  const touch = (event: TouchEvent) => {
    if (event.touches.length !== 2) return
    event.preventDefault()
    const [a, b] = Array.from(event.touches)
    if (!a || !b) return
    const distance = Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY)
    if (!gesture) {
      gesture = { distance: Math.max(1, distance), zoom: state.view().zoom }
      pinching = true
      drag = null
      state.onPinchStart?.()
    }
    zoomAt(
      (gesture.zoom * distance) / gesture.distance,
      (a.clientX + b.clientX) / 2,
      (a.clientY + b.clientY) / 2,
    )
  }
  const touchEnd = (event: TouchEvent) => {
    if (event.touches.length < 2) gesture = null
    if (event.touches.length === 0) pinching = false
  }

  // Non-passive, so the browser doesn't zoom or scroll the page as well.
  onSettled(() => {
    const node = viewport
    if (!node) return
    node.addEventListener("wheel", wheel, { passive: false })
    node.addEventListener("touchstart", touch, { passive: false })
    node.addEventListener("touchmove", touch, { passive: false })
    node.addEventListener("touchend", touchEnd)
    node.addEventListener("touchcancel", touchEnd)
    return () => {
      node.removeEventListener("wheel", wheel)
      node.removeEventListener("touchstart", touch)
      node.removeEventListener("touchmove", touch)
      node.removeEventListener("touchend", touchEnd)
      node.removeEventListener("touchcancel", touchEnd)
    }
  })

  const endPan = (event: PanPointerEvent) => {
    if (drag?.id !== event.pointerId) return
    drag = null
    if (event.currentTarget.hasPointerCapture(event.pointerId))
      event.currentTarget.releasePointerCapture(event.pointerId)
  }

  return {
    viewportRef: (element: HTMLDivElement) => {
      viewport = element
    },
    contentRef: (element: HTMLDivElement) => {
      content = element
    },
    zoomAt,
    startPan: (event: PanPointerEvent) => {
      if (pinching) return
      const { zoom, offset } = state.view()
      if (zoom === 1 || (event.button !== 0 && event.button !== 1)) return
      event.preventDefault()
      drag = { id: event.pointerId, x: event.clientX, y: event.clientY, offset }
      event.currentTarget.setPointerCapture(event.pointerId)
    },
    movePan: (event: PanPointerEvent) => {
      const start = drag
      if (!start || start.id !== event.pointerId || !viewport || !content)
        return
      const { zoom } = state.view()
      const shown = shownSize(content)
      const maxX = Math.max(0, (shown.width * zoom - viewport.clientWidth) / 2)
      const maxY = Math.max(
        0,
        (shown.height * zoom - viewport.clientHeight) / 2,
      )
      state.setView({
        zoom,
        offset: {
          x: Math.max(
            -maxX,
            Math.min(maxX, start.offset.x + event.clientX - start.x),
          ),
          y: Math.max(
            -maxY,
            Math.min(maxY, start.offset.y + event.clientY - start.y),
          ),
        },
      })
    },
    endPan,
  }
}

export function clampZoom(value: number) {
  return Math.max(1, Math.min(4, value))
}

function zoomAtPoint(
  viewport: HTMLDivElement,
  content: HTMLDivElement,
  zoom: number,
  offset: ImageZoomOffset,
  next: number,
  clientX: number,
  clientY: number,
) {
  const rect = viewport.getBoundingClientRect()
  const target = clampZoom(next)
  const factor = target / zoom
  const x = clientX - rect.left - rect.width / 2
  const y = clientY - rect.top - rect.height / 2
  const shown = shownSize(content)
  const maxX = Math.max(0, (shown.width * target - rect.width) / 2)
  const maxY = Math.max(0, (shown.height * target - rect.height) / 2)
  return {
    zoom: target,
    offset: {
      x: Math.max(-maxX, Math.min(maxX, x - (x - offset.x) * factor)),
      y: Math.max(-maxY, Math.min(maxY, y - (y - offset.y) * factor)),
    },
  }
}

/**
 * The size of what's actually visible in `content`: an `object-contain` image
 * leaves bands that panning shouldn't reach, so its fitted box counts, not
 * the box around it.
 */
function shownSize(content: HTMLDivElement) {
  const box = { width: content.offsetWidth, height: content.offsetHeight }
  const image = content.querySelector("img")
  if (!image || !image.naturalWidth || !image.naturalHeight) return box
  const scale = Math.min(
    box.width / image.naturalWidth,
    box.height / image.naturalHeight,
  )
  return {
    width: image.naturalWidth * scale,
    height: image.naturalHeight * scale,
  }
}
