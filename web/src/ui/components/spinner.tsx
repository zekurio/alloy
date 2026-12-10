import { t } from "@alloy/i18n"
import { omit } from "solid-js"

import { Loader2Icon, type IconProps } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

function Spinner(props: IconProps) {
  const rest = omit(props, "class")
  return (
    <Loader2Icon
      role="status"
      aria-label={t("Loading")}
      // Icons are decorative by default; this one is the status message.
      aria-hidden={undefined}
      class={cn("size-4 animate-spin", props.class)}
      {...rest}
    />
  )
}

export { Spinner }
