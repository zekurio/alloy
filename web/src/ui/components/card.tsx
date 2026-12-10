import type { ComponentProps } from "@solidjs/web"
import { omit } from "solid-js"

import { cva, type VariantProps } from "@/ui/lib/cva"
import { cn } from "@/ui/lib/utils"

const cardVariants = cva(
  "group/card flex flex-col overflow-hidden rounded-lg border text-foreground",
  {
    variants: {
      tone: {
        default: "border-border bg-surface",
        destructive: "border-destructive/40 bg-danger-soft",
      },
    },
    defaultVariants: {
      tone: "default",
    },
  },
)

/** Bordered panel; use Section for groups without a border. */
function Card(
  props: ComponentProps<"div"> & VariantProps<typeof cardVariants>,
) {
  const rest = omit(props, "class", "tone")
  const tone = () => props.tone ?? "default"

  return (
    <div
      data-slot="card"
      data-tone={tone()}
      class={cn(cardVariants({ tone: tone(), class: props.class }))}
      {...rest}
    />
  )
}

export { Card }
