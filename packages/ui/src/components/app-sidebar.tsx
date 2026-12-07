import { cn } from "@alloy/ui/lib/utils"
import { mergeProps } from "@base-ui/react/merge-props"
import { useRender } from "@base-ui/react/use-render"
import type { ComponentProps, ReactNode } from "react"

import { Tooltip, TooltipContent, TooltipTrigger } from "./tooltip"

function AppSidebar({ className, ...props }: ComponentProps<"aside">) {
  return (
    <aside
      data-slot="app-sidebar"
      className={cn(
        "relative z-10 flex h-full flex-col gap-4 overflow-hidden",
        "w-[var(--sidebar-rail)] border-r border-border/60 bg-background pt-[var(--app-content-padding)] pb-3",
        className,
      )}
      {...props}
    />
  )
}

const SIDEBAR_GROUP_CLASS = "flex flex-col gap-0.5 px-3"

function AppSidebarGroup({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      data-slot="app-sidebar-group"
      className={cn(SIDEBAR_GROUP_CLASS, className)}
      {...props}
    />
  )
}

/** An {@link AppSidebarGroup} exposed as a navigation landmark. */
function AppSidebarNav({ className, ...props }: ComponentProps<"nav">) {
  return (
    <nav
      data-slot="app-sidebar-group"
      className={cn(SIDEBAR_GROUP_CLASS, className)}
      {...props}
    />
  )
}

interface NavItemStyle {
  slot: string
  className: string
}

type NavItemProps = useRender.ComponentProps<"button"> & { active?: boolean }

function useNavItem(
  style: NavItemStyle,
  { className, active, title, render, ...props }: NavItemProps,
) {
  return useRender({
    defaultTagName: "button",
    props: mergeProps<"button">(
      {
        type: "button",
        title,
        "aria-label": title,
        "aria-current": active ? "page" : undefined,
        className: cn(style.className, className),
      },
      props,
    ),
    render,
    state: { slot: style.slot, active: active ?? false },
  })
}

const SIDEBAR_ITEM_STYLE: NavItemStyle = {
  slot: "app-sidebar-item",
  className: cn(
    "group/app-sidebar-item relative flex h-9 w-full shrink-0 items-center gap-3 rounded-lg px-3 text-left",
    "text-sm font-medium text-foreground-dim",
    "transition-colors duration-[var(--duration-fast)] ease-[var(--ease-out)]",
    "not-data-active:hover:bg-surface-raised not-data-active:hover:text-foreground",
    "focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
    // The whole row carries the current page, so the label and its glyph
    // never disagree about which item is active.
    "data-active:bg-surface-raised data-active:font-semibold data-active:text-foreground",
    "[&_svg]:size-[18px] [&_svg]:shrink-0",
  ),
}

/** An item's glyph; it takes the accent for the current page. */
function AppSidebarItemIcon({ className, ...props }: ComponentProps<"span">) {
  return (
    <span
      data-slot="app-sidebar-item-icon"
      className={cn(
        "flex size-5 shrink-0 items-center justify-center",
        "group-data-active/app-sidebar-item:text-accent",
        className,
      )}
      {...props}
    />
  )
}

function AppSidebarItemLabel({ className, ...props }: ComponentProps<"span">) {
  return (
    <span
      data-slot="app-sidebar-item-label"
      className={cn("min-w-0 flex-1 truncate leading-5", className)}
      {...props}
    />
  )
}

/** A hairline between groups of items. */
function AppSidebarSeparator({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      role="separator"
      data-slot="app-sidebar-separator"
      className={cn("mx-6 h-px shrink-0 bg-border/70", className)}
      {...props}
    />
  )
}

function AppSidebarItem(props: NavItemProps) {
  return useNavItem(SIDEBAR_ITEM_STYLE, props)
}

function AppSidebarItemTooltip({
  label,
  render,
  ...props
}: Omit<ComponentProps<typeof TooltipContent>, "children" | "side"> & {
  label: ReactNode
  render: ComponentProps<typeof TooltipTrigger>["render"]
}) {
  return (
    <Tooltip>
      <TooltipTrigger render={render} />
      <TooltipContent side="right" {...props}>
        {label}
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
