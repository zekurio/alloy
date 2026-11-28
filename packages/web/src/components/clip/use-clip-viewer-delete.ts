import type { ClipRow } from "@alloy/api"
import { t } from "@alloy/i18n"
import { useCallback, useState } from "react"

import { useDeleteClipMutation } from "@/lib/clip-queries"
import { errorMessage } from "@/lib/error-message"

export function useClipViewerDelete({
  row,
  onDeleted,
}: {
  row: ClipRow
  onDeleted?: () => void
}) {
  const deleteMutation = useDeleteClipMutation()
  const [open, setOpen] = useState(false)

  const confirm = useCallback(() => {
    deleteMutation.mutate(
      { clipId: row.id },
      {
        onSuccess: () => {
          setOpen(false)
          onDeleted?.()
        },
      },
    )
  }, [deleteMutation, onDeleted, row.id])

  return {
    open,
    setOpen,
    openDialog: useCallback(() => setOpen(true), []),
    pending: deleteMutation.isPending,
    error: deleteMutation.error
      ? errorMessage(deleteMutation.error, t("Couldn't delete clip"))
      : null,
    confirm,
  }
}
