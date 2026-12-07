import { t } from "@alloy/i18n"
import { FeedbackButton } from "@alloy/ui/components/feedback-button"
import { PlusIcon, UploadIcon } from "lucide-react"
import { useRef } from "react"

import { ACCEPT_LIST } from "./new-clip-helpers"
import { useWebUploadActionContext } from "./upload-flow-context"

type GlobalUploadControlVariant = "center" | "header" | "mobile"

/**
 * Global "Upload" entry point, mounted wherever the app exposes the upload
 * affordance. It picks a file and hands it to the shared full-screen editor
 * flow. Selection state lives above every trigger so the initiating button
 * can unmount while the editor is open without discarding the selected file.
 */
export function GlobalUploadControl({
  variant,
}: {
  variant: GlobalUploadControlVariant
}) {
  const webUploadAction = useWebUploadActionContext()
  const inputRef = useRef<HTMLInputElement>(null)

  const triggerClassName =
    variant === "mobile"
      ? "size-12 place-self-center rounded-full p-0 [&_svg]:!size-[22px]"
      : variant === "header"
        ? // Light on dark, apart from the purple that marks what's
          // selected, so the one action in the header doesn't read as a
          // toggle.
          "h-9 shrink-0 border-transparent bg-foreground px-3.5 text-sm font-semibold text-background hover:bg-neutral-800 hover:text-background [&_svg]:!size-4"
        : "shrink-0"
  const triggerLabel = t("Upload media")
  const compactErrorLabel =
    variant === "mobile" ? (
      <span className="sr-only">{t("Try again")}</span>
    ) : null

  const pending = webUploadAction.picking || webUploadAction.publishing
  return (
    <>
      <input
        ref={inputRef}
        type="file"
        accept={ACCEPT_LIST}
        className="hidden"
        onChange={(event) => {
          const file = event.currentTarget.files?.[0] ?? null
          event.currentTarget.value = ""
          void webUploadAction.select(file)
        }}
      />
      <FeedbackButton
        type="button"
        variant={variant === "header" ? "secondary" : "primary"}
        size="sm"
        className={triggerClassName}
        disabled={
          !webUploadAction.available ||
          pending ||
          webUploadAction.selected !== null
        }
        state={pending ? "pending" : webUploadAction.error ? "error" : "idle"}
        errorLabel={compactErrorLabel}
        title={webUploadAction.error ?? triggerLabel}
        onClick={() => {
          inputRef.current?.click()
        }}
      >
        <UploadTriggerContent iconOnly={variant === "mobile"} />
      </FeedbackButton>
    </>
  )
}

function UploadTriggerContent({ iconOnly = false }: { iconOnly?: boolean }) {
  return (
    <>
      {iconOnly ? <PlusIcon /> : <UploadIcon />}
      <span className={iconOnly ? "sr-only" : undefined}>{t("Upload")}</span>
    </>
  )
}
