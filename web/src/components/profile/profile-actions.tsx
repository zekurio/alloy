import { t } from "@alloy/i18n"
import { createSignal, Show } from "solid-js"

import { api } from "@/api/client"
import type { ProfileViewer } from "@/api/schema.gen"
import { errorMessage } from "@/lib/error-message"
import { FeedbackButton } from "@/ui/components/feedback-button"
import { ShieldOffIcon } from "@/ui/icons"

export function ProfileActions(props: {
  targetHandle: string
  viewer: ProfileViewer | null | undefined
  onChange: (next: ProfileViewer) => void
}) {
  const [pending, setPending] = createSignal(false)
  const [error, setError] = createSignal<string | null>(null)

  // Optimistic: the button hides at once and comes back if the call fails.
  const unblock = async (previous: ProfileViewer) => {
    setPending(true)
    setError(null)
    props.onChange({ ...previous, isBlocked: false })
    try {
      await api.unblockUser({ path: { username: props.targetHandle } })
    } catch (cause) {
      setError(errorMessage(cause, t("Something went wrong")))
      props.onChange(previous)
    } finally {
      setPending(false)
    }
  }

  return (
    <Show
      when={
        props.viewer && !props.viewer.isSelf && props.viewer.isBlocked
          ? props.viewer
          : null
      }
    >
      {(viewer) => (
        <FeedbackButton
          type="button"
          variant="ghost"
          size="sm"
          aria-label={t("Unblock")}
          title={error() ?? t("Unblock")}
          onClick={() => {
            if (!pending()) void unblock(viewer())
          }}
          disabled={pending()}
          state={pending() ? "pending" : error() ? "error" : "idle"}
          pendingLabel={t("Unblocking…")}
          errorLabel={t("Try again")}
        >
          <ShieldOffIcon />
          {t("Unblock")}
        </FeedbackButton>
      )}
    </Show>
  )
}
