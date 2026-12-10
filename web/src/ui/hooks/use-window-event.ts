import { createEffect, type Accessor } from "solid-js"

/**
 * Listens on `window` while the owner lives and `enabled` is true. The
 * listener is called as passed, so it always sees current reactive values.
 */
export function useWindowEvent<K extends keyof WindowEventMap>(
  type: K,
  listener: (event: WindowEventMap[K]) => void,
  options?: boolean | AddEventListenerOptions,
  enabled: boolean | Accessor<boolean> = true,
): void {
  const isEnabled = typeof enabled === "function" ? enabled : () => enabled

  createEffect(isEnabled, (on) => {
    if (!on) return
    const handleEvent = (event: WindowEventMap[K]) => listener(event)
    window.addEventListener(type, handleEvent, options)
    return () => window.removeEventListener(type, handleEvent, options)
  })
}
