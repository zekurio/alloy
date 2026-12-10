import type { ComponentProps } from "@solidjs/web"
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuItem,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@ui-sdk/solid/menu"
import { createUniqueId, omit } from "solid-js"

import {
  POPUP_MOTION_CLASS_NAME,
  resolveAnchor,
  type PopupAnchor,
} from "@/ui/components/popover"
import { CheckIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

type ClassProp = { class?: string }

function DropdownMenu(props: ComponentProps<typeof Menu>) {
  return <Menu {...props} />
}

function DropdownMenuTrigger(props: ComponentProps<typeof MenuTrigger>) {
  return <MenuTrigger {...props} />
}

function DropdownMenuContent(
  props: Omit<
    ComponentProps<typeof MenuContent>,
    "class" | "anchor" | "container"
  > &
    ClassProp & {
      anchor?: PopupAnchor
      /** Renders the menu into this element, like the player while fullscreen. */
      portalContainer?: ComponentProps<typeof MenuContent>["container"]
    },
) {
  const rest = omit(
    props,
    "class",
    "align",
    "alignOffset",
    "side",
    "sideOffset",
    "anchor",
    "portalContainer",
  )
  return (
    <MenuContent
      align={props.align ?? "start"}
      alignOffset={props.alignOffset ?? 0}
      side={props.side ?? "bottom"}
      sideOffset={props.sideOffset ?? 4}
      anchor={resolveAnchor(props.anchor)}
      container={props.portalContainer}
      class={cn(
        "z-50 max-h-(--available-height) w-(--anchor-width) min-w-[180px] max-md:min-w-48",
        "overflow-x-hidden overflow-y-auto rounded-lg bg-surface-raised p-1 text-foreground",
        "border border-border-strong shadow-md",
        "origin-(--transform-origin)",
        POPUP_MOTION_CLASS_NAME,
        "outline-none",
        props.class,
      )}
      {...rest}
    />
  )
}

/** Legacy (Base UI) names for selecting an item, kept for call sites. */
type LegacyItemHandlers = {
  /** Runs when the item is chosen, by pointer or keyboard. */
  onClick?: (event: Event) => void
  /** Whether choosing the item closes the menu. */
  closeOnClick?: boolean
}

function DropdownMenuItem(
  props: Omit<ComponentProps<typeof MenuItem>, "class" | "onClick"> &
    ClassProp &
    LegacyItemHandlers & {
      inset?: boolean
      variant?: "default" | "destructive"
    },
) {
  const rest = omit(
    props,
    "class",
    "inset",
    "variant",
    "onClick",
    "closeOnClick",
    "closeOnSelect",
    "onSelect",
  )
  return (
    <MenuItem
      data-inset={props.inset || undefined}
      data-variant={props.variant ?? "default"}
      destructive={props.variant === "destructive"}
      closeOnSelect={props.closeOnSelect ?? props.closeOnClick}
      onSelect={(event) => {
        props.onClick?.(event)
        return props.onSelect?.(event)
      }}
      class={cn(
        "group/dropdown-menu-item relative flex h-8 items-center gap-2.5 rounded-md px-3",
        "cursor-default text-sm leading-4 text-foreground-muted outline-none select-none",
        "data-highlighted:bg-foreground/6 data-highlighted:text-foreground",
        "data-inset:pl-6",
        "data-disabled:pointer-events-none data-disabled:opacity-50",
        "data-[variant=destructive]:text-danger",
        "data-[variant=destructive]:data-highlighted:bg-danger-soft data-[variant=destructive]:data-highlighted:text-danger",
        "[&_svg]:pointer-events-none [&_svg]:size-4 [&_svg]:shrink-0 [&_svg]:text-foreground-dim",
        "data-[variant=destructive]:[&_svg]:text-danger",
        "max-md:h-10 max-md:[&_svg]:size-[18px]",
        props.class,
      )}
      {...rest}
    />
  )
}

const CHECK_ITEM_CLASS_NAME = cn(
  "relative flex h-8 cursor-default items-center gap-2.5 rounded-md pr-8 pl-3 text-sm leading-4 text-foreground-muted outline-none select-none",
  "data-highlighted:bg-foreground/6 data-highlighted:text-foreground",
  "data-inset:pl-6",
  "data-disabled:pointer-events-none data-disabled:opacity-50",
  "[&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4",
  "max-md:h-10 max-md:[&_svg:not([class*='size-'])]:size-[18px]",
)

function ItemCheck() {
  return (
    <span
      class="text-accent pointer-events-none absolute right-2 inline-flex items-center justify-center"
      data-name="dropdown-menu-item-indicator"
    >
      <MenuItemIndicator>
        <CheckIcon />
      </MenuItemIndicator>
    </span>
  )
}

function DropdownMenuCheckboxItem(
  props: Omit<
    ComponentProps<typeof MenuCheckboxItem>,
    "class" | "value" | "closeOnSelect"
  > &
    ClassProp & {
      /** Identifies the item in the menu's `onCheckedChange`. */
      value?: string
      inset?: boolean
      closeOnClick?: boolean
    },
) {
  const fallbackValue = createUniqueId()
  const rest = omit(
    props,
    "class",
    "children",
    "inset",
    "value",
    "closeOnClick",
  )
  return (
    <MenuCheckboxItem
      value={props.value ?? fallbackValue}
      closeOnSelect={props.closeOnClick}
      data-inset={props.inset || undefined}
      class={cn(CHECK_ITEM_CLASS_NAME, props.class)}
      {...rest}
    >
      <ItemCheck />
      {props.children}
    </MenuCheckboxItem>
  )
}

function DropdownMenuRadioGroup(props: ComponentProps<typeof MenuRadioGroup>) {
  return <MenuRadioGroup {...props} />
}

function DropdownMenuRadioItem(
  props: Omit<ComponentProps<typeof MenuRadioItem>, "class" | "closeOnSelect"> &
    ClassProp & {
      inset?: boolean
      closeOnClick?: boolean
    },
) {
  const rest = omit(props, "class", "children", "inset", "closeOnClick")
  return (
    <MenuRadioItem
      closeOnSelect={props.closeOnClick}
      data-inset={props.inset || undefined}
      class={cn(CHECK_ITEM_CLASS_NAME, props.class)}
      {...rest}
    >
      <ItemCheck />
      {props.children}
    </MenuRadioItem>
  )
}

function DropdownMenuSeparator(
  props: Omit<ComponentProps<typeof MenuSeparator>, "class"> & ClassProp,
) {
  const rest = omit(props, "class")
  return (
    <MenuSeparator
      class={cn("-mx-1 my-1 h-px bg-border", props.class)}
      {...rest}
    />
  )
}

export {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
}
