import { t } from "@alloy/i18n"
import { revalidate, useNavigate } from "@solidjs/router"
import { createSignal, Show } from "solid-js"

import { api } from "@/api/client"
import { completeAccountExitFlow } from "@/lib/auth-flow"
import { errorMessage } from "@/lib/error-message"
import { currentUser, loadSession } from "@/lib/session"
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@/ui/components/alert-dialog"
import { Button } from "@/ui/components/button"
import { ConfirmDeleteDialog } from "@/ui/components/confirm-delete-dialog"
import { FeedbackButton } from "@/ui/components/feedback-button"
import { SettingRow, SettingRows } from "@/ui/components/setting-row"
import { EyeOffIcon, RotateCcwIcon, Trash2Icon } from "@/ui/icons"

type DangerAction = "disable" | "reactivate" | "delete"

function useAccountDangerActions() {
  const navigate = useNavigate()
  // The session user already carries `disabledAt`, so seed from it rather than
  // an isolated fetch that flashes a loading row each time the card mounts. The
  // actions below keep it current after a disable/reactivate.
  const [disabledAt, setDisabledAt] = createSignal<string | null>(
    () => currentUser()?.disabledAt ?? null,
  )
  // One in-flight lock and one latest failure for every action.
  const [pendingAction, setPendingAction] = createSignal<DangerAction | null>(
    null,
  )
  const [actionError, setActionError] = createSignal<string | null>(null)

  const exit = () =>
    completeAccountExitFlow({ navigate: () => navigate("/login") })

  async function disable() {
    const state = await api.disableMe()
    setDisabledAt(state.disabledAt)
    await exit()
  }

  async function reactivate() {
    await api.reactivateMe()
    setDisabledAt(null)
    await loadSession()
    revalidate()
  }

  async function deleteAccount() {
    await api.deleteMe()
    await exit()
  }

  async function start(action: DangerAction) {
    if (pendingAction() !== null) return
    const [run, fallback] =
      action === "disable"
        ? [disable, t("Couldn't disable account")]
        : action === "reactivate"
          ? [reactivate, t("Couldn't reactivate account")]
          : [deleteAccount, t("Couldn't delete account")]
    setPendingAction(action)
    setActionError(null)
    try {
      await run()
    } catch (cause) {
      setActionError(errorMessage(cause, fallback))
    } finally {
      setPendingAction(null)
    }
  }

  return {
    disabledAt,
    pending: () => pendingAction() !== null,
    pendingAction,
    actionError,
    clearActionError: () => setActionError(null),
    onDisable: () => start("disable"),
    onReactivate: () => start("reactivate"),
    onDelete: () => start("delete"),
  }
}

type DangerActions = ReturnType<typeof useAccountDangerActions>

function DisableAccountRow(props: { actions: DangerActions }) {
  const actions = () => props.actions

  return (
    <SettingRow
      title={
        actions().disabledAt() ? t("Reactivate account") : t("Disable account")
      }
      description={
        actions().disabledAt()
          ? t("Make your profile and clips visible again.")
          : t("Hide your profile and clips until you reactivate your account.")
      }
    >
      <Show
        when={actions().disabledAt()}
        fallback={
          <AlertDialog>
            <AlertDialogTrigger
              render={(triggerProps) => (
                <Button
                  {...triggerProps}
                  type="button"
                  variant="secondary"
                  size="sm"
                >
                  <EyeOffIcon />
                  {t("Disable")}
                </Button>
              )}
            />
            <AlertDialogContent>
              <AlertDialogHeader>
                <AlertDialogTitle>
                  {t("Disable your account?")}
                </AlertDialogTitle>
                <AlertDialogDescription>
                  {t(
                    "Your profile and clips will be hidden until you sign back in and reactivate.",
                  )}
                </AlertDialogDescription>
              </AlertDialogHeader>
              <Show when={actions().actionError()}>
                <p role="alert" class="text-destructive text-sm">
                  {actions().actionError()}
                </p>
              </Show>
              <AlertDialogFooter>
                <AlertDialogCancel disabled={actions().pending()}>
                  {t("Cancel")}
                </AlertDialogCancel>
                <AlertDialogAction
                  onClick={() => void actions().onDisable()}
                  disabled={actions().pending()}
                >
                  {actions().pendingAction() === "disable"
                    ? t("Disabling...")
                    : t("Disable account")}
                </AlertDialogAction>
              </AlertDialogFooter>
            </AlertDialogContent>
          </AlertDialog>
        }
      >
        <div class="flex flex-col items-end gap-1.5">
          <FeedbackButton
            type="button"
            variant="secondary"
            size="sm"
            onClick={() => void actions().onReactivate()}
            disabled={actions().pending()}
            state={
              actions().pendingAction() === "reactivate"
                ? "pending"
                : actions().actionError()
                  ? "error"
                  : "idle"
            }
            pendingLabel={t("Reactivating...")}
            errorLabel={t("Try again")}
          >
            <RotateCcwIcon />
            {t("Reactivate")}
          </FeedbackButton>
          <Show when={actions().actionError()}>
            <span role="alert" class="text-destructive text-xs">
              {actions().actionError()}
            </span>
          </Show>
        </div>
      </Show>
    </SettingRow>
  )
}

function DeleteAccountRow(props: { actions: DangerActions }) {
  const [deleteOpen, setDeleteOpen] = createSignal(false)
  const actions = () => props.actions

  return (
    <SettingRow
      title={t("Delete account")}
      description={t(
        "Permanently removes your account and clips. Can't be undone.",
      )}
    >
      <>
        <Button
          type="button"
          variant="danger"
          size="sm"
          onClick={() => setDeleteOpen(true)}
        >
          <Trash2Icon />
          {t("Delete account")}
        </Button>
        <ConfirmDeleteDialog
          open={deleteOpen()}
          onOpenChange={(open) => {
            setDeleteOpen(open)
            if (!open) actions().clearActionError()
          }}
          title={t("Delete your account?")}
          description={t("This can't be undone.")}
          confirmLabel={t("Delete account")}
          pendingLabel={
            actions().pendingAction() === "delete"
              ? t("Deleting...")
              : t("Delete account")
          }
          pending={actions().pending()}
          error={actions().actionError() ?? undefined}
          onConfirm={() => void actions().onDelete()}
        />
      </>
    </SettingRow>
  )
}

export function DangerZoneCard() {
  const actions = useAccountDangerActions()

  return (
    <SettingRows>
      <DisableAccountRow actions={actions} />
      <DeleteAccountRow actions={actions} />
    </SettingRows>
  )
}
