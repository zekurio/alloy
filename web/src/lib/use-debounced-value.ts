import { createEffect, createSignal, type Accessor } from "solid-js"

/**
 * `value`, settled: it follows the input once the input has stopped changing
 * for `delayMs`. The first value passes through at once.
 *
 *   const query = useDebouncedValue(() => input(), 250)
 */
export function useDebouncedValue<T>(
  value: Accessor<T>,
  delayMs: number,
): Accessor<T> {
  // Boxed, so a `T` that is itself a function or undefined stays a value.
  const [settled, setSettled] = createSignal<{ value: T } | null>(null)
  let first = true

  createEffect(value, (next) => {
    if (first) {
      first = false
      setSettled({ value: next })
      return
    }
    const handle = window.setTimeout(() => setSettled({ value: next }), delayMs)
    return () => window.clearTimeout(handle)
  })

  return () => {
    const current = settled()
    return current ? current.value : value()
  }
}
