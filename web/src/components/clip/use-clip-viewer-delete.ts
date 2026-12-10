import { t } from "@alloy/i18n"
import { createSignal, type Accessor } from "solid-js"

import { deleteClip, type ClipRow } from "@/lib/clip-queries"
import { errorMessage } from "@/lib/error-message"

export function useClipViewerDelete(options: {
  row: Accessor<ClipRow>
  onDeleted?: () => void
}) {
  const [open, setOpen] = createSignal(false)
  const [pending, setPending] = createSignal(false)
  const [error, setError] = createSignal<unknown>(null)

  const confirm = async () => {
    setPending(true)
    setError(null)
    try {
      await deleteClip(options.row().id)
    } catch (cause) {
      setError(cause)
      return
    } finally {
      setPending(false)
    }
    setOpen(false)
    options.onDeleted?.()
  }

  return {
    open,
    setOpen,
    openDialog: () => setOpen(true),
    pending,
    error: () => {
      const cause = error()
      return cause ? errorMessage(cause, t("Couldn't delete clip")) : null
    },
    confirm: () => void confirm(),
  }
}
