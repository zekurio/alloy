import type { ComponentProps, JSX } from "@solidjs/web"
import {
  Drawer as DrawerPrimitive,
  DrawerBackdrop as DrawerBackdropPrimitive,
  DrawerClose as DrawerClosePrimitive,
  DrawerContent as DrawerContentPrimitive,
  DrawerDescription as DrawerDescriptionPrimitive,
  DrawerTitle as DrawerTitlePrimitive,
  DrawerTrigger as DrawerTriggerPrimitive,
} from "@ui-sdk/solid/drawer"
import { omit } from "solid-js"

import {
  MODAL_FOOTER_BUTTON_CLASS_NAME,
  MODAL_OVERLAY_CLASS_NAME,
} from "@/ui/lib/modal"
import { cn } from "@/ui/lib/utils"

type ClassProp = { class?: string }

/** A sheet that rises from the bottom edge and swipes down to close. */
function DrawerRoot(props: ComponentProps<typeof DrawerPrimitive>) {
  return <DrawerPrimitive side="bottom" {...props} />
}

/**
 * Compose with another element through `render` (see `dialog.tsx`); the
 * legacy `asChild` prop has no Solid equivalent, since an element that
 * already exists can't take new props.
 */
function DrawerTrigger(props: ComponentProps<typeof DrawerTriggerPrimitive>) {
  return <DrawerTriggerPrimitive {...props} />
}

function DrawerClose(props: ComponentProps<typeof DrawerClosePrimitive>) {
  return <DrawerClosePrimitive {...props} />
}

/**
 * The grab bar at the top of the sheet. Decorative, as in the legacy design
 * system: the whole sheet takes the swipe, so this isn't UI SDK's
 * snap-point `DrawerHandle` button.
 */
function DrawerHandle(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const rest = omit(props, "class")
  return (
    <div
      data-slot="drawer-handle"
      class={cn(
        "mx-auto mt-2 mb-1 h-1 w-10 shrink-0 rounded-full bg-white/20",
        props.class,
      )}
      {...rest}
    />
  )
}

/** UI SDK fades the backdrop with the sheet's position, so it has no motion classes. */
function DrawerOverlay(
  props: Omit<ComponentProps<typeof DrawerBackdropPrimitive>, "class"> &
    ClassProp,
) {
  const rest = omit(props, "class")
  return (
    <DrawerBackdropPrimitive
      data-name="drawer-overlay"
      class={cn("fixed inset-0 z-50", MODAL_OVERLAY_CLASS_NAME, props.class)}
      {...rest}
    />
  )
}

/**
 * `container` renders the sheet into another element, like the player while
 * it is fullscreen, so the sheet shows above it.
 *
 * UI SDK places the sheet in its own full-screen viewport and slides it with
 * `translate`, so the legacy `fixed inset-x-0 bottom-0 mt-24` placement is
 * gone: a margin here would push the sheet off the bottom edge.
 */
function DrawerContent(
  props: Omit<ComponentProps<typeof DrawerContentPrimitive>, "class"> &
    ClassProp,
) {
  const rest = omit(props, "class")
  return (
    <>
      <DrawerOverlay />
      <DrawerContentPrimitive
        class={cn(
          "group/drawer-content flex h-auto max-h-[92dvh] w-full flex-col overflow-hidden rounded-t-lg border-t bg-background",
          props.class,
        )}
        {...rest}
      />
    </>
  )
}

function DrawerFooter(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const rest = omit(props, "class")
  return (
    <div
      data-slot="drawer-footer"
      class={cn(
        "mt-auto flex flex-col gap-2 p-4",
        MODAL_FOOTER_BUTTON_CLASS_NAME,
        props.class,
      )}
      {...rest}
    />
  )
}

function DrawerTitle(
  props: Omit<ComponentProps<typeof DrawerTitlePrimitive>, "class"> & ClassProp,
) {
  const rest = omit(props, "class")
  return (
    <DrawerTitlePrimitive
      class={cn("font-semibold text-foreground", props.class)}
      {...rest}
    />
  )
}

function DrawerDescription(
  props: Omit<ComponentProps<typeof DrawerDescriptionPrimitive>, "class"> &
    ClassProp,
) {
  const rest = omit(props, "class")
  return (
    <DrawerDescriptionPrimitive
      class={cn("text-sm text-muted-foreground", props.class)}
      {...rest}
    />
  )
}

export {
  DrawerRoot as Drawer,
  DrawerClose,
  DrawerContent,
  DrawerDescription,
  DrawerFooter,
  DrawerHandle,
  DrawerTitle,
  DrawerTrigger,
}
