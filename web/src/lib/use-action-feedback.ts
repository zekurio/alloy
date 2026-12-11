import { createSignal, onSettled, type Accessor } from "solid-js"

import { errorMessage } from "./error-message"

type ActionFeedback =
  | { state: "idle" | "pending" | "success" }
  | { state: "error"; message: string }

interface ActionFeedbackControls {
  feedback: Accessor<ActionFeedback>
  reset: () => void
  /**
   * Runs `action`, showing pending, then success (for `successDuration` ms)
   * or the error. An action that returns false was cancelled and goes back
   * to idle without either. Resolves with whether it completed.
   */
  run: (
    action: () => boolean | void | Promise<boolean | void>,
    fallbackError: string,
  ) => Promise<boolean>
}

/**
 * Button-sized feedback for one-off actions (copy, save, test webhook):
 * pair it with `FeedbackButton`'s `state`.
 */
export function useActionFeedback(
  successDuration = 1400,
): ActionFeedbackControls {
  const [feedback, setFeedback] = createSignal<ActionFeedback>({
    state: "idle",
  })
  let resetTimer: number | null = null

  const clearTimer = () => {
    if (resetTimer !== null) window.clearTimeout(resetTimer)
    resetTimer = null
  }

  onSettled(() => clearTimer)

  const reset = () => {
    clearTimer()
    setFeedback({ state: "idle" })
  }

  const run: ActionFeedbackControls["run"] = async (action, fallbackError) => {
    reset()
    setFeedback({ state: "pending" })
    try {
      const completed = await action()
      if (completed === false) {
        reset()
        return false
      }
      setFeedback({ state: "success" })
      resetTimer = window.setTimeout(reset, successDuration)
      return true
    } catch (cause) {
      setFeedback({
        state: "error",
        message: errorMessage(cause, fallbackError),
      })
      return false
    }
  }

  return { feedback, reset, run }
}

export type { ActionFeedback }
