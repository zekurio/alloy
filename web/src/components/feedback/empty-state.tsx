import { Dynamic, type ComponentProps, type JSX } from "@solidjs/web"
import { createMemo, merge, omit, Show, type Component } from "solid-js"

import { pickEmptyStateKaomoji } from "@/lib/kaomoji"
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/ui/components/empty"
import { CircleDashedIcon, type IconProps } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

type EmptyStateSize = "sm" | "md" | "lg"

interface EmptyStateProps extends ComponentProps<typeof Empty> {
  title: string
  hint?: JSX.Element
  /** Optional trailing action node (button, link). */
  action?: JSX.Element
  size?: EmptyStateSize
  /** Fill a page-level area (min height) instead of hugging its content. */
  fill?: boolean
  /** Icon for the media slot (from `@/ui/icons`). */
  icon?: Component<IconProps>
}

interface ContentEmptyStateProps extends Omit<EmptyStateProps, "icon"> {
  /** Stable face selection for the kaomoji. */
  seed: string | number
}

const sizeClasses = {
  sm: "py-8",
  md: "py-12",
  lg: "py-20",
} satisfies Record<EmptyStateSize, string>

const faceSizeClasses = {
  sm: "text-2xl",
  md: "text-4xl",
  lg: "text-5xl",
} satisfies Record<EmptyStateSize, string>

/**
 * Compact placeholder for empty inline lists (settings cards, admin panels)
 * where the full {@link EmptyState} would be too loud.
 */
export function ListEmpty(props: { title: string; class?: string }) {
  return (
    <p
      class={cn("text-foreground-muted py-6 text-center text-sm", props.class)}
    >
      {props.title}
    </p>
  )
}

/** Functional empty and error states use a consistent icon treatment. */
export function EmptyState(props: EmptyStateProps) {
  const rest = omit(props, "icon")
  return (
    <EmptyStateLayout
      media={
        <EmptyMedia variant="icon">
          <Dynamic
            component={props.icon ?? CircleDashedIcon}
            aria-hidden="true"
          />
        </EmptyMedia>
      }
      {...rest}
    />
  )
}

/** Spacious social and clip surfaces use a lightweight kaomoji treatment. */
export function ContentEmptyState(props: ContentEmptyStateProps) {
  const withDefaults = merge({ size: "md" as const }, props)
  const rest = omit(withDefaults, "seed")
  const face = createMemo(() => pickEmptyStateKaomoji(props.seed))
  return (
    <EmptyStateLayout
      media={
        <EmptyMedia>
          <span
            aria-hidden="true"
            class={cn(
              "font-mono leading-none whitespace-nowrap text-foreground-faint select-none",
              faceSizeClasses[withDefaults.size],
            )}
          >
            {face()}
          </span>
        </EmptyMedia>
      }
      {...rest}
    />
  )
}

function EmptyStateLayout(
  props: Omit<EmptyStateProps, "icon"> & { media: JSX.Element },
) {
  const rest = omit(
    props,
    "title",
    "hint",
    "action",
    "size",
    "fill",
    "media",
    "class",
  )
  return (
    <Empty
      class={cn(
        sizeClasses[props.size ?? "md"],
        props.fill && "min-h-[22rem]",
        props.class,
      )}
      {...rest}
    >
      <EmptyHeader>
        {props.media}
        <EmptyTitle>{props.title}</EmptyTitle>
        <Show when={props.hint}>
          <EmptyDescription>{props.hint}</EmptyDescription>
        </Show>
      </EmptyHeader>
      <Show when={props.action}>
        <EmptyContent>{props.action}</EmptyContent>
      </Show>
    </Empty>
  )
}
