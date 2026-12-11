import type { ComponentProps } from "@solidjs/web"
import { omit } from "solid-js"

import { cn } from "@/ui/lib/utils"

/** Monospaced key cap for keyboard shortcut hints. */
function Kbd(props: ComponentProps<"kbd">) {
  const rest = omit(props, "class")
  return (
    <kbd
      data-slot="kbd"
      class={cn(
        "pointer-events-none inline-flex h-5 min-w-5 items-center justify-center px-1",
        "rounded-md border border-border bg-surface-raised",
        "font-sans text-2xs leading-3 font-medium text-foreground-muted select-none",
        "[&_svg:not([class*='size-'])]:size-3",
        props.class,
      )}
      {...rest}
    />
  )
}

export { Kbd }
