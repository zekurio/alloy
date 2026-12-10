import type { ComponentProps, JSX } from "@solidjs/web"
import {
  Tooltip as TooltipPrimitive,
  TooltipArrow as TooltipArrowPrimitive,
  TooltipContent as TooltipContentPrimitive,
  TooltipTrigger as TooltipTriggerPrimitive,
} from "@ui-sdk/solid/tooltip"
import { createContext, omit, useContext } from "solid-js"

import { POPUP_MOTION_CLASS_NAME } from "@/ui/components/popover"
import { cn } from "@/ui/lib/utils"

/** Base UI's default hover delay, which tooltips outside a provider keep. */
const DEFAULT_TOOLTIP_DELAY = 600

/**
 * UI SDK groups tooltips without a provider (the next one opens at once
 * while another is open), but has no shared delay, so the provider only
 * sets the delay for the tooltips inside it.
 */
const TooltipDelayContext = createContext<number | null>(null)

function TooltipProvider(props: { delay?: number; children?: JSX.Element }) {
  return (
    <TooltipDelayContext value={props.delay ?? 0}>
      {props.children}
    </TooltipDelayContext>
  )
}

function TooltipRoot(props: ComponentProps<typeof TooltipPrimitive>) {
  const providerDelay = useContext(TooltipDelayContext)
  const rest = omit(props, "delay")
  return (
    <TooltipPrimitive
      delay={props.delay ?? providerDelay ?? DEFAULT_TOOLTIP_DELAY}
      {...rest}
    />
  )
}

function TooltipTrigger(props: ComponentProps<typeof TooltipTriggerPrimitive>) {
  return <TooltipTriggerPrimitive {...props} />
}

function TooltipContent(
  props: Omit<ComponentProps<typeof TooltipContentPrimitive>, "class"> & {
    class?: string
  },
) {
  const rest = omit(
    props,
    "class",
    "side",
    "sideOffset",
    "align",
    "alignOffset",
    "children",
  )
  return (
    <TooltipContentPrimitive
      side={props.side ?? "top"}
      sideOffset={props.sideOffset ?? 4}
      align={props.align ?? "center"}
      alignOffset={props.alignOffset ?? 0}
      class={cn(
        "z-50 inline-flex w-fit max-w-xs origin-(--transform-origin) items-center gap-1.5 rounded-md bg-foreground px-3 py-1.5 text-xs text-background has-data-[slot=kbd]:pr-1.5 **:data-[slot=kbd]:relative **:data-[slot=kbd]:isolate **:data-[slot=kbd]:z-50 **:data-[slot=kbd]:rounded-sm",
        // UI SDK marks a tooltip that opened at once, while another was open,
        // with `data-instant`; it skips the entrance like Base UI's did.
        POPUP_MOTION_CLASS_NAME,
        "data-instant:transition-none",
        props.class,
      )}
      {...rest}
    >
      {props.children}
      <TooltipArrowPrimitive class="bg-foreground fill-foreground z-50 size-2.5 rotate-45 rounded-[2px] data-[side=bottom]:-top-1 data-[side=left]:top-1/2! data-[side=left]:-right-1 data-[side=left]:-translate-y-1/2 data-[side=right]:top-1/2! data-[side=right]:-left-1 data-[side=right]:-translate-y-1/2 data-[side=top]:-bottom-1" />
    </TooltipContentPrimitive>
  )
}

export {
  TooltipRoot as Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
}
