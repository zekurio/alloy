import type { ComponentProps, JSX } from "@solidjs/web"
import {
  Combobox as ComboboxPrimitive,
  ComboboxClear as ComboboxClearPrimitive,
  ComboboxContent as ComboboxContentPrimitive,
  ComboboxEmpty as ComboboxEmptyPrimitive,
  ComboboxInput as ComboboxInputPrimitive,
  ComboboxItem as ComboboxItemPrimitive,
  ComboboxItemIndicator,
  ComboboxList as ComboboxListPrimitive,
  ComboboxTrigger as ComboboxTriggerPrimitive,
  type ListItem,
} from "@ui-sdk/solid/combobox"
import { createMemo, omit, Show } from "solid-js"

import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
} from "@/ui/components/input-group"
import {
  POPUP_MOTION_CLASS_NAME,
  resolveAnchor,
  type PopupAnchor,
} from "@/ui/components/popover"
import { CheckIcon, ChevronDownIcon, XIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

type ClassProp = { class?: string }

type DistributiveOmit<T, K extends PropertyKey> = T extends unknown
  ? Omit<T, K>
  : never

type ComboboxRootProps<
  T,
  Multiple extends boolean | undefined = false,
> = DistributiveOmit<
  ComponentProps<typeof ComboboxPrimitive<T, Multiple>>,
  "items"
> & {
  /**
   * Every option's value, as in the legacy (Base UI) combobox. Labels come
   * from `itemToLabel` (or the legacy `itemToStringLabel`), so the input
   * shows the chosen option's name.
   */
  items?: readonly T[]
  /** Legacy name for `query`: the input's text, controlled. */
  inputValue?: string
  /** Legacy name for `onQueryChange`. */
  onInputValueChange?: (inputValue: string) => void
  /** Legacy name for `itemToLabel`. */
  itemToStringLabel?: (item: T) => string
}

function ComboboxRoot<T, Multiple extends boolean | undefined = false>(
  props: ComboboxRootProps<T, Multiple>,
) {
  const rest = omit(
    props,
    "items",
    "inputValue",
    "onInputValueChange",
    "itemToStringLabel",
    "itemToLabel",
    "query",
    "onQueryChange",
  )
  const toLabel = (item: T) => {
    const label = props.itemToLabel ?? props.itemToStringLabel
    return label ? label(item) : String(item)
  }
  const items = createMemo(() =>
    props.items?.map((value): ListItem<T> => ({
      value,
      label: toLabel(value),
    })),
  )
  return (
    <ComboboxPrimitive<T, Multiple>
      // SAFETY: `rest` is these props without the keys this wrapper reads,
      // which it passes again below.
      {...(rest as ComponentProps<typeof ComboboxPrimitive<T, Multiple>>)}
      items={items()}
      query={props.query ?? props.inputValue}
      onQueryChange={(query, details) => {
        props.onQueryChange?.(query, details)
        props.onInputValueChange?.(query)
      }}
      itemToLabel={toLabel}
    />
  )
}

function ComboboxClear(props: ComponentProps<typeof ComboboxClearPrimitive>) {
  return (
    <ComboboxClearPrimitive
      render={(clearProps) => (
        <InputGroupButton
          {...clearProps}
          // Button stamps its own `data-slot`, so the trigger finds the clear
          // button by this name to hide itself while a value can be cleared.
          data-name="combobox-clear"
          variant="ghost"
          size="icon-xs"
        />
      )}
      {...props}
    >
      <XIcon class="pointer-events-none" />
    </ComboboxClearPrimitive>
  )
}

/**
 * The text field in an input group, with the open button and an optional
 * clear button at its end. `children` go inside the group too, like an icon
 * addon at its start.
 */
function ComboboxInput(
  props: Omit<ComponentProps<typeof ComboboxInputPrimitive>, "class"> &
    ClassProp & {
      children?: JSX.Element
      showTrigger?: boolean
      showClear?: boolean
    },
) {
  const rest = omit(
    props,
    "class",
    "children",
    "disabled",
    "showTrigger",
    "showClear",
  )
  return (
    <InputGroup
      class={cn(
        "w-auto",
        // UI SDK keeps the input's own `data-slot="combobox-input"`, so the
        // group's `input-group-control` focus ring is repeated for it here.
        "has-[[data-slot=combobox-input]:focus-visible]:border-accent-border has-[[data-slot=combobox-input]:focus-visible]:bg-surface-raised has-[[data-slot=combobox-input]:focus-visible]:ring-2 has-[[data-slot=combobox-input]:focus-visible]:ring-accent-border/20 has-[[data-slot=combobox-input]:focus-visible]:ring-inset",
        props.class,
      )}
    >
      <ComboboxInputPrimitive
        render={(inputProps) => (
          <InputGroupInput {...inputProps} disabled={props.disabled ?? false} />
        )}
        {...rest}
      />
      <InputGroupAddon align="inline-end">
        <Show when={props.showTrigger ?? true}>
          <ComboboxTriggerPrimitive
            disabled={props.disabled ?? false}
            render={(triggerProps) => (
              <InputGroupButton
                {...triggerProps}
                size="icon-xs"
                variant="ghost"
                data-name="input-group-button"
                class="group-has-data-[name=combobox-clear]/input-group:hidden data-pressed:bg-transparent [&_svg:not([class*='size-'])]:size-4"
              >
                <ChevronDownIcon class="text-muted-foreground pointer-events-none size-4" />
              </InputGroupButton>
            )}
          />
        </Show>
        <Show when={props.showClear}>
          <ComboboxClear disabled={props.disabled ?? false} />
        </Show>
      </InputGroupAddon>
      {props.children}
    </InputGroup>
  )
}

function ComboboxContent(
  props: Omit<
    ComponentProps<typeof ComboboxContentPrimitive>,
    "class" | "anchor"
  > &
    ClassProp & { anchor?: PopupAnchor },
) {
  const rest = omit(
    props,
    "class",
    "side",
    "sideOffset",
    "align",
    "alignOffset",
    "anchor",
  )
  return (
    <ComboboxContentPrimitive
      side={props.side ?? "bottom"}
      sideOffset={props.sideOffset ?? 6}
      align={props.align ?? "start"}
      alignOffset={props.alignOffset ?? 0}
      anchor={resolveAnchor(props.anchor)}
      data-chips={String(!!props.anchor)}
      class={cn(
        "group/combobox-content relative max-h-(--available-height) w-(--anchor-width) max-w-(--available-width) min-w-[calc(var(--anchor-width)+--spacing(7))] origin-(--transform-origin) overflow-hidden rounded-lg bg-popover text-popover-foreground shadow-md ring-1 ring-foreground/10 data-[chips=true]:min-w-(--anchor-width) *:data-[slot=input-group]:m-1 *:data-[slot=input-group]:mb-0 *:data-[slot=input-group]:h-8 *:data-[slot=input-group]:border-input/30 *:data-[slot=input-group]:bg-input/30 *:data-[slot=input-group]:shadow-none",
        // The list reads the popup's room, which doesn't inherit.
        "[--list-height:var(--available-height)]",
        POPUP_MOTION_CLASS_NAME,
        props.class,
      )}
      {...rest}
    />
  )
}

function ComboboxList(
  props: Omit<ComponentProps<typeof ComboboxListPrimitive>, "class"> &
    ClassProp,
) {
  const rest = omit(props, "class")
  return (
    <ComboboxListPrimitive
      class={cn(
        "max-h-[min(calc(--spacing(72)---spacing(9)),calc(var(--list-height)---spacing(9)))] scroll-py-1 overflow-y-auto overscroll-contain p-1 has-data-empty:p-0",
        props.class,
      )}
      {...rest}
    />
  )
}

function ComboboxItem<T>(
  props: Omit<ComponentProps<typeof ComboboxItemPrimitive<T>>, "class"> &
    ClassProp,
) {
  const rest = omit(props, "class", "children")
  return (
    <ComboboxItemPrimitive<T>
      class={cn(
        "relative flex w-full cursor-default items-center gap-2 rounded-md py-1 pr-8 pl-1.5 text-sm outline-hidden select-none data-highlighted:bg-accent data-highlighted:text-accent-foreground not-data-[variant=destructive]:data-highlighted:**:text-accent-foreground data-disabled:pointer-events-none data-disabled:opacity-50 [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4",
        props.class,
      )}
      {...rest}
    >
      {props.children}
      <ComboboxItemIndicator class="pointer-events-none absolute right-2 flex size-4 items-center justify-center">
        <CheckIcon class="pointer-events-none" />
      </ComboboxItemIndicator>
    </ComboboxItemPrimitive>
  )
}

/** Shown while no option matches; UI SDK sets `data-empty` on it then. */
function ComboboxEmpty(
  props: Omit<ComponentProps<typeof ComboboxEmptyPrimitive>, "class"> &
    ClassProp,
) {
  const rest = omit(props, "class")
  return (
    <ComboboxEmptyPrimitive
      class={cn(
        "hidden w-full justify-center py-2 text-center text-sm text-muted-foreground data-empty:flex",
        props.class,
      )}
      {...rest}
    />
  )
}

export {
  ComboboxRoot as Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
}
