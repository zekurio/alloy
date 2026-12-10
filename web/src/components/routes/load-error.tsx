import { t } from "@alloy/i18n"

import { EmptyState } from "@/components/feedback/empty-state"
import { Button } from "@/ui/components/button"
import { Callout } from "@/ui/components/callout"
import { AlertCircleIcon, CircleAlertIcon, RefreshCcwIcon } from "@/ui/icons"

function RetryButton(props: { onRetry: () => void }) {
  return (
    <Button variant="outline" size="sm" onClick={() => props.onRetry()}>
      <RefreshCcwIcon />
      {t("Try again")}
    </Button>
  )
}

/** A page body whose first load failed. */
export function LoadErrorState(props: { title: string; onRetry: () => void }) {
  return (
    <EmptyState
      icon={AlertCircleIcon}
      size="lg"
      title={props.title}
      action={<RetryButton onRetry={props.onRetry} />}
    />
  )
}

/** A settings panel whose data failed to load. */
export function LoadErrorCallout(props: {
  message: string | null
  onRetry: () => void
}) {
  return (
    <Callout tone="destructive">
      <CircleAlertIcon />
      <div class="flex flex-1 items-center justify-between gap-3">
        <span>{props.message}</span>
        <RetryButton onRetry={props.onRetry} />
      </div>
    </Callout>
  )
}
