import type { ComponentProps, JSX } from "@solidjs/web"
import { omit, Show } from "solid-js"

import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/ui/components/tooltip"
import { cn } from "@/ui/lib/utils"

function AppSidebar(props: ComponentProps<"aside">) {
  const rest = omit(props, "class")
  return (
    <aside
      data-slot="app-sidebar"
      class={cn(
        "relative z-10 flex h-full flex-col gap-4 overflow-hidden",
        "w-[var(--sidebar-rail)] border-r border-border/60 bg-background pt-3 pb-3",
        props.class,
      )}
      {...rest}
    />
  )
}

const SIDEBAR_GROUP_CLASS = "flex flex-col gap-0.5 px-3"

function AppSidebarGroup(props: ComponentProps<"div">) {
  const rest = omit(props, "class")
  return (
    <div
      data-slot="app-sidebar-group"
      class={cn(SIDEBAR_GROUP_CLASS, props.class)}
      {...rest}
    />
  )
}

/** An {@link AppSidebarGroup} exposed as a navigation landmark. */
function AppSidebarNav(props: ComponentProps<"nav">) {
  const rest = omit(props, "class")
  return (
    <nav
      data-slot="app-sidebar-group"
      class={cn(SIDEBAR_GROUP_CLASS, props.class)}
      {...rest}
    />
  )
}

const SIDEBAR_ITEM_CLASS = cn(
  "group/app-sidebar-item relative flex h-9 w-full shrink-0 items-center gap-3 rounded-lg px-3 text-left",
  "text-sm font-medium text-foreground-dim",
  "transition-colors duration-[var(--duration-fast)] ease-[var(--ease-out)]",
  "not-data-active:not-aria-[current=page]:hover:bg-surface-raised not-data-active:not-aria-[current=page]:hover:text-foreground",
  "focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
  // The whole row carries the current page, so the label and its glyph
  // never disagree about which item is active. Links get `data-active` from
  // the router; `aria-current` also covers an `active` set by hand, which
  // the router leaves alone (it rewrites `data-active` on every navigation).
  "data-active:bg-surface-raised data-active:text-foreground",
  "aria-[current=page]:bg-surface-raised aria-[current=page]:text-foreground",
  "[&_svg]:size-[18px] [&_svg]:shrink-0",
)

type AppSidebarItemProps = Omit<JSX.HTMLAttributes<HTMLElement>, "ref"> & {
  /**
   * Renders the item as a link. The router marks the current one with
   * `data-active` and `aria-current`, which the item's styles key off.
   */
  href?: string
  /**
   * Marks the item as the current page by hand: for buttons, or for links
   * whose active state the URL alone doesn't decide.
   */
  active?: boolean
}

/** A sidebar row: a link with `href`, a button otherwise. */
function AppSidebarItem(props: AppSidebarItemProps) {
  const rest = omit(props, "class", "active", "title", "href")
  const shared = () => ({
    "data-slot": "app-sidebar-item",
    title: props.title,
    "aria-label": props.title,
    class: cn(SIDEBAR_ITEM_CLASS, props.class),
  })
  return (
    <Show
      when={props.href}
      fallback={
        <button
          type="button"
          aria-current={props.active ? "page" : undefined}
          data-active={props.active ? "" : undefined}
          {...shared()}
          {...rest}
        />
      }
    >
      {(href) => (
        <a
          href={href()}
          // Left unset otherwise, so the router keeps managing it.
          aria-current={props.active ? "page" : undefined}
          {...shared()}
          {...rest}
        />
      )}
    </Show>
  )
}

/** An item's glyph; it takes the accent for the current page. */
function AppSidebarItemIcon(props: ComponentProps<"span">) {
  const rest = omit(props, "class")
  return (
    <span
      data-slot="app-sidebar-item-icon"
      class={cn(
        "flex size-5 shrink-0 items-center justify-center",
        "group-data-active/app-sidebar-item:text-accent group-aria-[current=page]/app-sidebar-item:text-accent",
        props.class,
      )}
      {...rest}
    />
  )
}

function AppSidebarItemLabel(props: ComponentProps<"span">) {
  const rest = omit(props, "class")
  return (
    <span
      data-slot="app-sidebar-item-label"
      class={cn("min-w-0 flex-1 truncate leading-5", props.class)}
      {...rest}
    />
  )
}

/** A hairline between groups of items. */
function AppSidebarSeparator(props: ComponentProps<"div">) {
  const rest = omit(props, "class")
  return (
    <div
      role="separator"
      data-slot="app-sidebar-separator"
      class={cn("mx-3 h-px shrink-0 bg-border/70", props.class)}
      {...rest}
    />
  )
}

type AppSidebarItemTooltipProps = Omit<
  ComponentProps<typeof TooltipContent>,
  "children" | "side"
> & {
  label: JSX.Element
  render: ComponentProps<typeof TooltipTrigger>["render"]
}

function AppSidebarItemTooltip(props: AppSidebarItemTooltipProps) {
  const rest = omit(props, "label", "render")
  return (
    <Tooltip>
      <TooltipTrigger render={props.render} />
      <TooltipContent side="right" {...rest}>
        {props.label}
      </TooltipContent>
    </Tooltip>
  )
}

export {
  AppSidebar,
  AppSidebarGroup,
  AppSidebarItem,
  AppSidebarItemIcon,
  AppSidebarItemLabel,
  AppSidebarItemTooltip,
  AppSidebarNav,
  AppSidebarSeparator,
}
