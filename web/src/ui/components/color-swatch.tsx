import type { ComponentProps } from "@solidjs/web"
import { omit } from "solid-js"

import { cn } from "@/ui/lib/utils"

/**
 * Checkerboard used behind translucent colours so alpha is visible rather than
 * blending into whatever the swatch happens to sit on.
 */
const ALPHA_CHECKERBOARD =
  "repeating-conic-gradient(oklch(0.5 0 0 / 0.35) 0% 25%, transparent 0% 50%) 50% / 8px 8px"

/**
 * Renders any CSS colour by handing the string straight to the browser, so
 * `oklch()`, `color-mix()`, and keywords preview correctly without the app
 * having to understand them.
 */
export function ColorSwatch(
  props: Omit<ComponentProps<"span">, "color"> & { color: string },
) {
  const rest = omit(props, "color", "class")

  return (
    <span
      aria-hidden="true"
      class={cn(
        "border-border relative block size-full overflow-hidden rounded-md border",
        props.class,
      )}
      style={{ background: ALPHA_CHECKERBOARD }}
      {...rest}
    >
      <span class="absolute inset-0" style={{ background: props.color }} />
    </span>
  )
}
