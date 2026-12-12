import { useBeforeLeave, type BeforeLeaveEventArgs } from "@solidjs/router"
import { createEffect, createSignal } from "solid-js"

import { t } from "@/i18n"
import { librarySearchHref } from "@/lib/library-search"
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
import { Button } from "@/ui/components/button"
import { ArrowLeftIcon } from "@/ui/icons"

import {
  isLeavingOnPurpose,
  useLibrarySearch,
} from "./library-entry-navigation"

export function BackToLibraryButton() {
  const search = useLibrarySearch()
  return (
    <Button
      variant="secondary"
      render={(buttonProps) => (
        <a {...buttonProps} href={librarySearchHref("/library", search())} />
      )}
    >
      <ArrowLeftIcon />
      {t("Back to library")}
    </Button>
  )
}

/** Whether a navigation leaves the current page (not just its search). */
function leavesPath(event: BeforeLeaveEventArgs): boolean {
  // History steps carry no target; going back or forward leaves the editor.
  if (typeof event.to === "number") return true
  const next = new URL(event.to, window.location.origin)
  return next.pathname !== event.from.pathname
}

/**
 * Asks before an editor with unsaved edits is left: the prev/next arrows,
 * sidebar links and the browser's back button all go through the router, so
 * one leave handler covers them. Closing or reloading the window gets the
 * browser's own prompt. Leaving on purpose (Cancel, or after a delete) goes
 * through `leaveEditorWithoutPrompt`.
 */
export function LibraryEditorLeaveGuard(props: { hasUnsavedEdits: boolean }) {
  const [blocked, setBlocked] = createSignal<BeforeLeaveEventArgs | null>(null)

  useBeforeLeave((event) => {
    if (isLeavingOnPurpose() || event.defaultPrevented) return
    if (!props.hasUnsavedEdits) return
    // Search-only updates keep the editor mounted, so the edits survive them.
    if (!leavesPath(event)) return
    event.preventDefault()
    setBlocked(() => event)
  })

  createEffect(
    () => props.hasUnsavedEdits,
    (dirty) => {
      if (!dirty) return
      const block = (event: BeforeUnloadEvent) => event.preventDefault()
      window.addEventListener("beforeunload", block)
      return () => window.removeEventListener("beforeunload", block)
    },
  )

  return (
    <AlertDialog
      open={blocked() !== null}
      onOpenChange={(next) => {
        if (!next) setBlocked(null)
      }}
    >
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{t("You have unsaved changes.")}</AlertDialogTitle>
          <AlertDialogDescription>
            {t("Leave without saving? Your edits will be lost.")}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>{t("Keep editing")}</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={() => {
              const event = blocked()
              setBlocked(null)
              event?.retry(true)
            }}
          >
            {t("Discard changes")}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}
