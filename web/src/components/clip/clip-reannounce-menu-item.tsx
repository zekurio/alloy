import { t } from "@alloy/i18n"
import { createSignal } from "solid-js"

import { reannounceClip } from "@/lib/clip-queries"
import { DropdownMenuItem } from "@/ui/components/dropdown-menu"
import { MegaphoneIcon } from "@/ui/icons"

export function ClipReannounceMenuItem(props: {
  clipId: string
  disabled: boolean
}) {
  const [pending, setPending] = createSignal(false)
  const reannounce = () => {
    setPending(true)
    // `reannounceClip` toasts both outcomes and never rejects.
    void reannounceClip(props.clipId).finally(() => setPending(false))
  }
  return (
    <DropdownMenuItem
      onSelect={reannounce}
      disabled={props.disabled || pending()}
    >
      <MegaphoneIcon />
      {pending() ? t("Queuing announcement…") : t("Reannounce")}
    </DropdownMenuItem>
  )
}
