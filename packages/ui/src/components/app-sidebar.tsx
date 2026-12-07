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
        "relative z-10 flex h-full flex-col overflow-hidden",
        // The 4px top inset centers the first item on the 48px page toolbar.
        "w-[var(--sidebar-rail)] border-r border-border/60 bg-background py-2",
        className,
      )}
      {...props}
    />
  )
}

const SIDEBAR_GROUP_CLASS = "flex flex-col items-center gap-1 px-1"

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
    "group/app-sidebar-item relative flex w-full shrink-0 flex-col items-center justify-center gap-1 rounded-lg pt-1.5 pb-2",
    "text-foreground-dim",
    "transition-colors duration-[var(--duration-fast)] ease-[var(--ease-out)]",
    "not-data-active:hover:text-foreground",
    "focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
    "data-active:text-foreground",
    // A bar on the rail's edge marks the current page.
    "before:absolute before:top-[22px] before:-left-1 before:h-6 before:w-[3px] before:-translate-y-1/2 before:rounded-r-full before:bg-accent before:opacity-0 before:transition-opacity data-active:before:opacity-100",
    "[&_svg]:size-5 [&_svg]:shrink-0",
  ),
}

/** The pill behind an item's glyph; it fills in for the active page. */
function AppSidebarItemIcon({ className, ...props }: ComponentProps<"span">) {
  return (
    <span
      data-slot="app-sidebar-item-icon"
      className={cn(
        "flex h-8 w-12 items-center justify-center rounded-full",
        "transition-colors duration-[var(--duration-fast)] ease-[var(--ease-out)]",
        "group-not-data-active/app-sidebar-item:group-hover/app-sidebar-item:bg-surface-raised",
        "group-data-active/app-sidebar-item:bg-accent-soft group-data-active/app-sidebar-item:text-accent",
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
      className={cn(
        "max-w-full truncate px-1 text-xs leading-4 font-medium tracking-[-0.01em]",
        "group-data-active/app-sidebar-item:font-semibold group-data-active/app-sidebar-item:text-accent",
        className,
      )}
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
}
