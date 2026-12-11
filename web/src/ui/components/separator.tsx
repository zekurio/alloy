import type { ComponentProps } from "@solidjs/web"
import { Separator as SeparatorPrimitive } from "@ui-sdk/solid/separator"
import { omit } from "solid-js"

import { cn, type WithClass } from "@/ui/lib/utils"

function SeparatorRoot(
  props: WithClass<ComponentProps<typeof SeparatorPrimitive>>,
) {
  const rest = omit(props, "class", "orientation")
  return (
    <SeparatorPrimitive
      orientation={props.orientation ?? "horizontal"}
      class={cn(
        "shrink-0 bg-border data-horizontal:h-px data-horizontal:w-full data-vertical:w-px data-vertical:self-stretch",
        props.class,
      )}
      {...rest}
    />
  )
}

export { SeparatorRoot as Separator }
