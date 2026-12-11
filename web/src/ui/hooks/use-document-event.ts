import { createEffect, type Accessor } from "solid-js"

/**
 * Listens on `document` while the owner lives and `enabled` is true. The
 * listener is called as passed, so it always sees current reactive values.
 */
export function useDocumentEvent<K extends keyof DocumentEventMap>(
  type: K,
  listener: (event: DocumentEventMap[K]) => void,
  options?: boolean | AddEventListenerOptions,
  enabled: boolean | Accessor<boolean> = true,
): void {
  const isEnabled = typeof enabled === "function" ? enabled : () => enabled

  createEffect(isEnabled, (on) => {
    if (!on) return
    const handleEvent = (event: DocumentEventMap[K]) => listener(event)
    document.addEventListener(type, handleEvent, options)
    return () => document.removeEventListener(type, handleEvent, options)
  })
}
