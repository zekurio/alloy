import { createEffect, type Accessor } from "solid-js"

/**
 * Calls `tick` every `intervalMs` while `active()` is true and the tab is
 * visible (a hidden tab catches up on its next tick). The usual tick
 * revalidates a query, which refetches quietly: the old value stays on
 * screen and nothing reads as pending.
 *
 *   // A clip that is still encoding re-polls every 2.5 s.
 *   usePolling(
 *     () => clip().status === "processing",
 *     2500,
 *     () => revalidate(getClip.keyFor(props.clipId)),
 *   )
 */
export function usePolling(
  active: Accessor<boolean>,
  intervalMs: number,
  tick: () => void,
): void {
  createEffect(active, (on) => {
    if (!on) return
    const handle = window.setInterval(() => {
      if (document.visibilityState === "visible") tick()
    }, intervalMs)
    return () => window.clearInterval(handle)
  })
}
