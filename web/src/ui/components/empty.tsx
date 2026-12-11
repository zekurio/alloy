import type { ComponentProps } from "@solidjs/web"
import { omit } from "solid-js"

import { cn } from "@/ui/lib/utils"

function Empty(props: ComponentProps<"div">) {
  const rest = omit(props, "class")
  return (
    <div
      data-slot="empty"
      class={cn(
        "flex w-full min-w-0 flex-1 flex-col items-center justify-center gap-4 rounded-xl border-dashed p-6 text-center text-balance",
        props.class,
      )}
      {...rest}
    />
  )
}

function EmptyHeader(props: ComponentProps<"div">) {
  const rest = omit(props, "class")
  return (
    <div
      data-slot="empty-header"
      class={cn("flex max-w-sm flex-col items-center gap-2", props.class)}
      {...rest}
    />
  )
}

function EmptyMedia(
  props: ComponentProps<"div"> & { variant?: "default" | "icon" },
) {
  const rest = omit(props, "class", "variant")
  const variant = () => props.variant ?? "default"
  return (
    <div
      data-slot="empty-icon"
      data-variant={variant()}
      class={cn(
        "mb-2 flex shrink-0 items-center justify-center [&_svg]:pointer-events-none [&_svg]:shrink-0",
        variant() === "icon" &&
          "size-10 rounded-lg bg-muted text-foreground [&_svg:not([class*='size-'])]:size-5",
        props.class,
      )}
      {...rest}
    />
  )
}

function EmptyTitle(props: ComponentProps<"div">) {
  const rest = omit(props, "class")
  return (
    <div
      data-slot="empty-title"
      class={cn("font-heading text-sm font-medium tracking-tight", props.class)}
      {...rest}
    />
  )
}

function EmptyDescription(props: ComponentProps<"p">) {
  const rest = omit(props, "class")
  return (
    <p
      data-slot="empty-description"
      class={cn(
        "text-sm/relaxed text-foreground-muted [&>a]:underline [&>a]:underline-offset-4 [&>a:hover]:text-primary",
        props.class,
      )}
      {...rest}
    />
  )
}

function EmptyContent(props: ComponentProps<"div">) {
  const rest = omit(props, "class")
  return (
    <div
      data-slot="empty-content"
      class={cn(
        "flex w-full max-w-sm min-w-0 flex-col items-center gap-2.5 text-sm text-balance",
        props.class,
      )}
      {...rest}
    />
  )
}

export {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
}
