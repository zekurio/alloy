import type { ComponentProps } from "@solidjs/web"
import { omit } from "solid-js"

import { cn } from "@/ui/lib/utils"

function Skeleton(props: ComponentProps<"div">) {
  const rest = omit(props, "class")
  return (
    <div
      data-slot="skeleton"
      class={cn("animate-pulse rounded-md bg-muted", props.class)}
      {...rest}
    />
  )
}

export { Skeleton }
