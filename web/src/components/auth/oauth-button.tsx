import { t } from "@alloy/i18n"
import type { ComponentProps } from "@solidjs/web"
import { omit } from "solid-js"

import { Button } from "@/ui/components/button"
import { UserKeyIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

type OAuthButtonProps = Omit<ComponentProps<typeof Button>, "children"> & {
  /** Human-readable provider name, rendered as "Continue with {displayName}". */
  displayName: string
  pendingLabel?: string
}

export function OAuthButton(props: OAuthButtonProps) {
  const rest = omit(props, "displayName", "pendingLabel", "class")
  return (
    <Button
      type="button"
      variant="secondary"
      size="lg"
      class={cn("gap-3", props.class)}
      {...rest}
    >
      <UserKeyIcon class="size-4" />
      <span class="truncate">
        {props.pendingLabel ??
          t("Continue with {displayName}", { displayName: props.displayName })}
      </span>
    </Button>
  )
}
