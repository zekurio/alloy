import { createSignal, type Accessor } from "solid-js"

export interface Mutation<Args extends unknown[], Result> {
  /** Runs the write; rejects with what it threw. */
  run: (...args: Args) => Promise<Result>
  /** Runs the write and leaves the failure to `error()`. */
  mutate: (...args: Args) => void
  pending: Accessor<boolean>
  /** Why the latest run failed, until the next run or `reset()`. */
  error: Accessor<unknown>
  /** The latest run's result, until the next run or `reset()`. */
  data: Accessor<Result | undefined>
  reset: () => void
}

/**
 * The submit state the admin dialogs show around one write (the legacy
 * `useMutation`): pending, the last error and the last result. The write
 * itself is usually an `action`, which holds its own writes until it
 * settles; this state lives outside it, so "Saving…" and the error show
 * while the action is still running.
 */
export function createMutation<Args extends unknown[], Result>(
  write: (...args: Args) => Promise<Result>,
): Mutation<Args, Result> {
  const [pending, setPending] = createSignal(false)
  const [error, setError] = createSignal<unknown>(null)
  // Boxed, so a result that is a function or undefined stays a value.
  const [data, setData] = createSignal<{ value: Result } | null>(null)
  let latest = 0

  const run = async (...args: Args): Promise<Result> => {
    const id = ++latest
    setPending(true)
    setError(null)
    setData(null)
    try {
      const value = await write(...args)
      if (id === latest) setData({ value })
      return value
    } catch (cause) {
      if (id === latest) setError(() => cause)
      throw cause
    } finally {
      if (id === latest) setPending(false)
    }
  }

  return {
    run,
    mutate: (...args) => {
      run(...args).catch(() => {
        // Shown through `error()`.
      })
    },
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
