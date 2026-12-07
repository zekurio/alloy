import { cn } from "@alloy/ui/lib/utils"
import type { ComponentProps } from "react"

/** Every clip and screenshot list: one card, in rows of 16:9 frames. */
export function ClipGrid({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      data-slot="clip-grid"
      className={cn(
        // Columns floor at 300px, four across a 1440px window, and stretch
        // with `1fr` to fill the row, so there's no dead right gutter.
        "grid grid-cols-1 gap-x-4 gap-y-7 md:[grid-template-columns:repeat(auto-fill,minmax(min(300px,100%),1fr))]",
        // content-visibility inside a scroll container has known iOS WebKit
        // scroll-geometry bugs (wrong scrollHeight, unscrollable regions), so
        // the render-skipping optimization is desktop-only.
        "md:[&>*]:[contain-intrinsic-size:260px] md:[&>*]:[content-visibility:auto]",
        className,
      )}
      {...props}
    />
  )
}
