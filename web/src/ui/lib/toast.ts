import { t } from "@alloy/i18n"
import type { JSX } from "@solidjs/web"
import {
  createToaster,
  type ToastOptions as ToasterOptions,
} from "@ui-sdk/solid/toast"

import { isStringValue } from "@/lib/contracts"

/**
 * The app's toast queue, shown by the `Toaster` in components/sonner.tsx.
 * Four seconds, as the sonner toasts this replaces lasted.
 */
export const appToaster = createToaster({ duration: 4000 })

export interface ToastOptions {
  /** Reuses a toast: one with this id that's still showing is updated. */
  id?: string
  description?: JSX.Element
  /** Milliseconds; `Infinity` keeps it until dismissed. */
  duration?: number
  /** The toast's one inline button. Pressing it also dismisses the toast. */
  action?: {
    label: JSX.Element
    onClick: (event: Event | undefined) => void
  }
}

type ToastType = "success" | "info" | "warning" | "error"

// Most callers pass t() output, which this leaves unchanged. Raw runtime
// errors such as "Failed to fetch" also reach toasts; translating here
// localizes the ones the catalog knows.
function translateText(value: JSX.Element): JSX.Element {
  return isStringValue(value) ? t(value) : value
}

function show(type: ToastType) {
  return (message: JSX.Element, data?: ToastOptions): string => {
    // Unset keys stay absent so the toaster's defaults apply.
    const options: ToasterOptions<JSX.Element> = {}
    if (data?.id !== undefined) options.id = data.id
    if (data?.duration !== undefined) options.duration = data.duration
    if (data?.description !== undefined) {
      options.description = translateText(data.description)
    }
    const action = data?.action
    if (action) {
      options.action = {
        label: action.label,
        onAction: (event) => {
          action.onClick(event)
        },
      }
    }
    // Closing is always the round corner dismiss button, and a
    // caller-provided action stays the toast's only inline button.
    return appToaster[type](translateText(message), options)
  }
}

export const toast = {
  success: show("success"),
  info: show("info"),
  warning: show("warning"),
  error: show("error"),
  /** Closes the toast with this id, or every toast. */
  dismiss: (id?: string): void => appToaster.dismiss(id),
}
