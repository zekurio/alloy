import type { ComponentProps } from "@solidjs/web"
import {
  ScrollArea as ScrollAreaPrimitive,
  ScrollAreaScrollbar,
  ScrollAreaThumb,
  ScrollAreaViewport,
} from "@ui-sdk/solid/scroll-area"
import { omit } from "solid-js"

import { cn } from "@/ui/lib/utils"

/**
 * Vertical scroller whose scrollbar floats over the content, so content keeps
 * its full width even where native scrollbars take a gutter (Windows, Linux).
 * The scrollbar shows while the area is hovered or scrolling. Padding belongs
 * on the viewport, the element that scrolls, which `viewportRef` reaches too.
 */
export function ScrollArea(
  props: Omit<ComponentProps<typeof ScrollAreaPrimitive>, "class"> & {
    class?: string
    viewportClass?: string
    /** Legacy spelling of `viewportClass`. */
    viewportClassName?: string
    viewportRef?: (element: HTMLDivElement) => void
  },
) {
  const rest = omit(
    props,
    "class",
    "viewportClass",
    "viewportClassName",
    "viewportRef",
    "children",
  )
  return (
    <ScrollAreaPrimitive
      type="hover"
      class={cn("flex min-h-0 flex-col", props.class)}
      {...rest}
    >
      <ScrollAreaViewport
        ref={(element: HTMLDivElement) => props.viewportRef?.(element)}
        class={cn(
          "focus-visible:ring-ring min-h-0 flex-1 outline-none focus-visible:ring-2 focus-visible:ring-inset",
          props.viewportClass ?? props.viewportClassName,
        )}
      >
        {props.children}
      </ScrollAreaViewport>
      <ScrollAreaScrollbar
        orientation="vertical"
        class="flex w-2.5 justify-center p-0.5 opacity-0 transition-opacity delay-300 data-visible:opacity-100 data-visible:delay-0"
      >
        <ScrollAreaThumb class="bg-border-strong hover:bg-border-emphasis w-full rounded-full transition-colors" />
      </ScrollAreaScrollbar>
    </ScrollAreaPrimitive>
  )
}
