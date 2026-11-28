import { t } from "@alloy/i18n"
import { ConfirmDeleteDialog } from "@alloy/ui/components/confirm-delete-dialog"

export function DeleteClipDialog({
  open,
  onOpenChange,
  pending,
  error,
  title,
  onConfirm,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  pending: boolean
  error?: string | null
  title: string
  onConfirm: () => void
}) {
  return (
    <ConfirmDeleteDialog
      open={open}
      onOpenChange={onOpenChange}
      title={t("Delete this clip?")}
      description={t(
        '"{title}" will be removed from the server. This can\'t be undone.',
        { title },
      )}
      confirmLabel={t("Delete clip")}
      pendingLabel={t("Deleting...")}
      pending={pending}
      error={error}
      onConfirm={onConfirm}
    />
  )
}
