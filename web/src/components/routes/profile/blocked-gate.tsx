import { t } from "@alloy/i18n"

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/ui/components/alert-dialog"

type BlockedGateProps = {
  open: boolean
  handle: string
  onReveal: () => void
  onCancel: () => void
}

export function BlockedGate(props: BlockedGateProps) {
  return (
    <AlertDialog
      open={props.open}
      onOpenChange={(next) => {
        if (!next) props.onCancel()
      }}
    >
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{t("Show this profile?")}</AlertDialogTitle>
          <AlertDialogDescription>
            {t(
              "You've blocked @{handle}. Do you want to show their profile anyway?",
              { handle: props.handle },
            )}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>{t("Go back")}</AlertDialogCancel>
          <AlertDialogAction onClick={() => props.onReveal()}>
            {t("Show profile")}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}
