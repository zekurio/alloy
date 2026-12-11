import {
  ConfirmActionDialog,
  type ConfirmActionDialogProps,
} from "@/ui/components/confirm-action-dialog"

type ConfirmDeleteDialogProps = Omit<ConfirmActionDialogProps, "confirmVariant">

function ConfirmDeleteDialog(props: ConfirmDeleteDialogProps) {
  return <ConfirmActionDialog {...props} confirmVariant="destructive" />
}

export { ConfirmDeleteDialog }
