import type { ComponentProps, JSX } from "@solidjs/web"
import { merge, omit, Show } from "solid-js"

import { cva, type VariantProps } from "@/ui/lib/cva"
import { cn, type ClassValue } from "@/ui/lib/utils"

const badgeVariants = cva(
  cn(
    "group/badge inline-flex h-5 items-center gap-1.5 px-2",
    "overflow-hidden rounded-md border whitespace-nowrap",
    "font-medium",
    "transition-colors",
    "focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-1 focus-visible:outline-none",
    "[&>svg]:pointer-events-none [&>svg]:size-2.5",
  ),
  {
    variants: {
      variant: {
        default: "border-border bg-surface-raised text-foreground-muted",
        accent: "border-accent-border bg-accent-soft text-accent",
        danger: "border-danger/40 bg-danger-soft text-danger",
      },
      size: {
        // Plain-text badge for real words ("You", "Disabled", queue names).
        text: "font-sans text-xs",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "text",
    },
  },
)

type BadgeProps = Omit<ComponentProps<"span">, "class"> &
  VariantProps<typeof badgeVariants> & {
    class?: ClassValue
    /** Renders another element with the badge's props, e.g. a link. */
    render?: (props: JSX.HTMLAttributes<HTMLElement>) => JSX.Element
  }

function Badge(props: BadgeProps) {
  const rest = omit(props, "class", "variant", "size", "render")
  const elementProps = merge(rest, {
    get class() {
      return cn(
        badgeVariants({ variant: props.variant, size: props.size }),
        props.class,
      )
    },
    "data-slot": "badge",
    get "data-variant"() {
      return props.variant ?? "default"
    },
    get "data-size"() {
      return props.size ?? "text"
    },
  })

  return (
    <Show when={props.render} fallback={<span {...elementProps} />}>
      {(render) => <>{render()(elementProps)}</>}
    </Show>
  )
}

function NumberBadge(props: ComponentProps<"span">) {
  const rest = omit(props, "class")
  return (
    <span
      class={cn(
        "bg-surface-raised text-foreground inline-flex h-5 min-w-5 items-center justify-center rounded-full border-2 border-background px-1 text-xs font-semibold leading-none tabular-nums",
        props.class,
      )}
      {...rest}
    />
  )
}

export { Badge, NumberBadge }
