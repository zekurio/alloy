import { t } from "@alloy/i18n"
import type { JSX } from "@solidjs/web"

import { Button } from "@/ui/components/button"
import { FeedbackButton } from "@/ui/components/feedback-button"
import {
  ResponsiveDialogClose,
  ResponsiveDialogFooter,
} from "@/ui/components/responsive-dialog"

/** Cancel and submit for the admin form dialogs. */
export function AdminDialogFooter(props: {
  pending: boolean
  /** The last submit failed, so the button offers to try again. */
  failed: boolean
  /** Blocks submitting, e.g. while the form is unchanged or incomplete. */
  disabled?: boolean
  pendingLabel: string
  children: JSX.Element
}) {
  return (
    <ResponsiveDialogFooter>
      <ResponsiveDialogClose
        render={(closeProps) => (
          <Button
            {...closeProps}
            type="button"
            variant="ghost"
            disabled={props.pending}
          />
        )}
      >
        {t("Cancel")}
      </ResponsiveDialogClose>
      <FeedbackButton
        type="submit"
        state={props.pending ? "pending" : props.failed ? "error" : "idle"}
        pendingLabel={props.pendingLabel}
        errorLabel={t("Try again")}
        disabled={props.pending || (props.disabled ?? false)}
      >
        {props.children}
      </FeedbackButton>
    </ResponsiveDialogFooter>
  )
}
