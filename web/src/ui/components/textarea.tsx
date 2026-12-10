import type { ComponentProps } from "@solidjs/web"
import { omit } from "solid-js"

import { fieldControlClassName } from "@/ui/lib/field-control"
import { cn } from "@/ui/lib/utils"

function Textarea(props: ComponentProps<"textarea">) {
  const rest = omit(props, "class")
  return (
    <textarea
      data-slot="textarea"
      class={cn(
        fieldControlClassName,
        "flex field-sizing-content min-h-24 w-full px-3.5 py-3 text-base leading-relaxed placeholder:text-muted-foreground disabled:bg-input/50",
        props.class,
      )}
      {...rest}
    />
  )
}

export { Textarea }
