import type { ComponentProps } from "@solidjs/web"
import { omit } from "solid-js"

import { cva, type VariantProps } from "@/ui/lib/cva"
import { cn } from "@/ui/lib/utils"

const calloutVariants = cva(
  "flex items-start gap-2 rounded-md border p-3 text-sm [&>svg]:mt-0.5 [&>svg]:size-4 [&>svg]:shrink-0",
  {
    variants: {
      tone: {
        neutral: "border-border bg-surface text-foreground-muted",
        info: "border-info/30 bg-info-soft text-foreground",
        warning: "border-warning/30 bg-warning-soft text-warning",
        destructive: "border-destructive/40 bg-danger-soft text-destructive",
      },
    },
    defaultVariants: {
      tone: "neutral",
    },
  },
)

/**
 * Inline notice box for errors, warnings, and hints. Pass an icon as the
 * first child for a leading glyph. Destructive/warning tones announce as
 * `role="alert"` unless a role is passed explicitly.
 */
function Callout(
  props: ComponentProps<"div"> & VariantProps<typeof calloutVariants>,
) {
  const rest = omit(props, "class", "tone", "role")
  const tone = () => props.tone ?? "neutral"
  const impliedRole = () =>
    tone() === "destructive" || tone() === "warning" ? "alert" : undefined

  return (
    <div
      data-slot="callout"
      data-tone={tone()}
      role={props.role ?? impliedRole()}
      class={cn(calloutVariants({ tone: tone(), class: props.class }))}
      {...rest}
    />
  )
}

export { Callout }
