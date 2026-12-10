import { t } from "@alloy/i18n"

import { ConfirmDeleteDialog } from "@/ui/components/confirm-delete-dialog"

export function DeleteClipDialog(props: {
  open: boolean
  onOpenChange: (open: boolean) => void
  pending: boolean
  error?: string | null
  title: string
  onConfirm: () => void
}) {
  return (
    <ConfirmDeleteDialog
      open={props.open}
      onOpenChange={props.onOpenChange}
      title={t("Delete this clip?")}
      description={t(
        '"{title}" will be removed from the server. This can\'t be undone.',
        { title: props.title },
      )}
      confirmLabel={t("Delete clip")}
      pendingLabel={t("Deleting...")}
      pending={props.pending}
      error={props.error ?? undefined}
      onConfirm={props.onConfirm}
    />
  )
}
