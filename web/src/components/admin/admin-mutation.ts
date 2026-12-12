import { createSignal } from "solid-js"

/**
 * The submit state the admin dialogs show around one write: pending, the
 * last error and the last result. The write
 * itself is usually an `action`, which holds its own writes until it
 * settles; this state lives outside it, so "Saving…" and the error show
 * while the action is still running.
 */
export function createMutation<Result>(write: () => Promise<Result>) {
  const [pending, setPending] = createSignal(false)
  const [error, setError] = createSignal<unknown>(null)
  // Boxed, so a result that is a function or undefined stays a value.
  const [data, setData] = createSignal<{ value: Result } | null>(null)
  let latest = 0

  const mutate = async () => {
    const id = ++latest
    setPending(true)
    setError(null)
    setData(null)
    try {
      const value = await write()
      if (id === latest) setData({ value })
    } catch (cause) {
      if (id === latest) setError(() => cause)
    } finally {
      if (id === latest) setPending(false)
    }
  }

  return {
    mutate: () => void mutate(),
    pending,
    error,
    data: () => data()?.value,
    reset: () => {
      latest += 1
      setPending(false)
      setError(null)
      setData(null)
    },
  }
}
