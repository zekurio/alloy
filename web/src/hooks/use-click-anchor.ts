import { createSignal } from "solid-js"

/**
 * A popup anchor at the pointer: the point where the trigger was pressed, so
 * a menu opens where the click landed rather than at the trigger's edge.
 */
export function useClickAnchor() {
  const [open, setOpen] = createSignal(false)
  // Read by the popup when it positions, never rendered, so a plain variable.
  let point = { x: 0, y: 0 }
  let isOpen = false
  const anchor = {
    getBoundingClientRect: () =>
      DOMRect.fromRect({ x: point.x, y: point.y, width: 1, height: 1 }),
  }

  const onOpenChange = (nextOpen: boolean) => {
    isOpen = nextOpen
    setOpen(nextOpen)
  }

  const onTriggerPointerDown = (event: PointerEvent) => {
    if (isOpen) return
    point = { x: event.clientX, y: event.clientY }
  }

  return { anchor, open, onOpenChange, onTriggerPointerDown } as const
}
