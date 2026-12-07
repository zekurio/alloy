import {
  useEffect,
  useEffectEvent,
  useRef,
  type Dispatch,
  type PointerEvent,
  type RefObject,
  type SetStateAction,
} from "react"

type ImageZoomOffset = { x: number; y: number }

/** Zoom and pan change together, so they live in one state. */
export type ImageZoomView = { zoom: number; offset: ImageZoomOffset }

type Gesture = { distance: number; zoom: number }
type Drag = { id: number; x: number; y: number; offset: ImageZoomOffset }

type ZoomState = {
  view: ImageZoomView
  setView: Dispatch<SetStateAction<ImageZoomView>>
  onPinchStart?: () => void
  /** The wheel zooms without Ctrl, for a viewer with nothing to scroll. */
  plainWheel?: boolean
}

type ZoomRefs = {
  viewportRef: RefObject<HTMLDivElement | null>
  contentRef: RefObject<HTMLDivElement | null>
  pinching: RefObject<boolean>
  gesture: RefObject<Gesture | null>
  drag: RefObject<Drag | null>
}

export function useImageZoomInteractions(state: ZoomState) {
  const refs = useImageZoomGestureState(state)
  const pan = useImageZoomPan({
    ...state,
    viewportRef: refs.viewportRef,
    contentRef: refs.contentRef,
    pinching: refs.pinching,
    drag: refs.drag,
  })
  const zoomAt = (next: number, clientX: number, clientY: number) => {
    const viewport = refs.viewportRef.current
    const content = refs.contentRef.current
    if (!viewport || !content) return
    state.setView((current) =>
      zoomAtPoint(
        viewport,
        content,
        current.zoom,
        current.offset,
        next,
        clientX,
        clientY,
      ),
    )
  }
  return {
    viewportRef: refs.viewportRef,
    contentRef: refs.contentRef,
    zoomAt,
    ...pan,
  }
}

function useImageZoomGestureState({
  view: { zoom, offset },
  setView,
  onPinchStart,
  plainWheel = false,
}: ZoomState): ZoomRefs {
  const viewportRef = useRef<HTMLDivElement>(null)
  const contentRef = useRef<HTMLDivElement>(null)
  const pinching = useRef(false)
  const gesture = useRef<Gesture | null>(null)
  const drag = useRef<Drag | null>(null)
  const zoomAt = useEffectEvent(
    (next: number, clientX: number, clientY: number) => {
      const viewport = viewportRef.current
      const content = contentRef.current
      if (!viewport || !content) return
      setView(
        zoomAtPoint(viewport, content, zoom, offset, next, clientX, clientY),
      )
    },
  )
  const wheelZoom = useEffectEvent((event: WheelEvent) => {
    if (!event.ctrlKey && !plainWheel) return
    event.preventDefault()
    // A trackpad pinch arrives as Ctrl+wheel in small steps; a mouse wheel
    // notch is ~100px, so it gets a gentler rate (about 1.2× a notch).
    const rate = event.ctrlKey ? 0.01 : 0.002
    zoomAt(zoom * Math.exp(-event.deltaY * rate), event.clientX, event.clientY)
  })
  const touchZoom = useEffectEvent((event: TouchEvent) => {
    if (event.touches.length !== 2) return
    event.preventDefault()
    const [a, b] = Array.from(event.touches)
    const distance = Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY)
    if (!gesture.current) {
      gesture.current = { distance: Math.max(1, distance), zoom }
      pinching.current = true
      drag.current = null
      onPinchStart?.()
    }
    zoomAt(
      (gesture.current.zoom * distance) / gesture.current.distance,
      (a.clientX + b.clientX) / 2,
      (a.clientY + b.clientY) / 2,
    )
  })
  useEffect(() => {
    const viewport = viewportRef.current
    if (!viewport) return
    const wheel = (event: WheelEvent) => wheelZoom(event)
    const touch = (event: TouchEvent) => touchZoom(event)
    const end = (event: TouchEvent) => {
      if (event.touches.length < 2) gesture.current = null
      if (event.touches.length === 0) pinching.current = false
    }
    viewport.addEventListener("wheel", wheel, { passive: false })
    viewport.addEventListener("touchstart", touch, { passive: false })
    viewport.addEventListener("touchmove", touch, { passive: false })
    viewport.addEventListener("touchend", end)
    viewport.addEventListener("touchcancel", end)
    return () => {
      viewport.removeEventListener("wheel", wheel)
      viewport.removeEventListener("touchstart", touch)
      viewport.removeEventListener("touchmove", touch)
      viewport.removeEventListener("touchend", end)
      viewport.removeEventListener("touchcancel", end)
    }
  }, [])
  return { viewportRef, contentRef, pinching, gesture, drag }
}

function useImageZoomPan({
  view: { zoom, offset },
  setView,
  viewportRef,
  contentRef,
  pinching,
  drag,
}: ZoomState &
  Pick<ZoomRefs, "viewportRef" | "contentRef" | "pinching" | "drag">) {
  const endPan = (event: PointerEvent<HTMLDivElement>) => {
    if (drag.current?.id !== event.pointerId) return
    drag.current = null
    if (event.currentTarget.hasPointerCapture(event.pointerId))
      event.currentTarget.releasePointerCapture(event.pointerId)
  }
  return {
    startPan: (event: PointerEvent<HTMLDivElement>) => {
      if (pinching.current) return
      if (zoom === 1 || (event.button !== 0 && event.button !== 1)) return
      event.preventDefault()
      drag.current = {
        id: event.pointerId,
        x: event.clientX,
        y: event.clientY,
        offset,
      }
      event.currentTarget.setPointerCapture(event.pointerId)
    },
    movePan: (event: PointerEvent<HTMLDivElement>) => {
      const start = drag.current
      const viewport = viewportRef.current
      const content = contentRef.current
      if (!start || start.id !== event.pointerId || !viewport || !content)
        return
      const shown = shownSize(content)
      const maxX = Math.max(0, (shown.width * zoom - viewport.clientWidth) / 2)
      const maxY = Math.max(
        0,
        (shown.height * zoom - viewport.clientHeight) / 2,
      )
      const nextOffset = {
        x: Math.max(
          -maxX,
          Math.min(maxX, start.offset.x + event.clientX - start.x),
        ),
        y: Math.max(
          -maxY,
          Math.min(maxY, start.offset.y + event.clientY - start.y),
        ),
      }
      setView((current) => ({ ...current, offset: nextOffset }))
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
