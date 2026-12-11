import type { ComponentProps, JSX } from "@solidjs/web"
/*
 * Composing a trigger or close with another component
 * ---------------------------------------------------
 * UI SDK parts take `render`, a function of the part's props (and state)
 * that returns the element to render. Spread those props onto it, so the
 * part's handlers, ARIA attributes and ref stay connected; your own props
 * go after the spread. Children can be passed inside, as here, or on the
 * part. Every trigger, close and item in `@/ui/components` works this way:
 *
 *   <DialogTrigger
 *     render={(props) => <Button {...props} variant="ghost" size="icon" />}
 *   />
 *
 * Legacy `render={<Button ... />}` and `asChild` become this form.
 */
import {
  Dialog as DialogPrimitive,
  DialogBackdrop as DialogBackdropPrimitive,
  DialogClose as DialogClosePrimitive,
  DialogContent as DialogContentPrimitive,
  DialogDescription as DialogDescriptionPrimitive,
  DialogTitle as DialogTitlePrimitive,
  DialogTrigger as DialogTriggerPrimitive,
} from "@ui-sdk/solid/dialog"
import type { DialogContentState } from "@ui-sdk/solid/dialog"
import { createContext, omit, Show, useContext } from "solid-js"

import {
  MODAL_FOOTER_BUTTON_CLASS_NAME,
  MODAL_OVERLAY_CLASS_NAME,
} from "@/ui/lib/modal"
import { cn } from "@/ui/lib/utils"

/**
 * Dialog timing: a settled ease-out entrance, and a quicker exit so closing
 * never feels like it lags behind the click. Shared by the backdrop and the
 * popup so the two move as one. UI SDK keeps the popup mounted until these
 * transitions from `data-starting-style` / to `data-ending-style` finish.
 */
const DIALOG_MOTION_CLASS_NAME =
  "duration-200 ease-[var(--ease-out)] data-ending-style:duration-150 data-ending-style:ease-in motion-reduce:transition-none"

/** The backdrop's look, shared with AlertDialog, whose backdrop is its own part. */
const DIALOG_OVERLAY_CLASS_NAME = cn(
  "fixed inset-0 isolate z-50",
  MODAL_OVERLAY_CLASS_NAME,
  "transition-opacity",
  DIALOG_MOTION_CLASS_NAME,
  "data-starting-style:opacity-0 data-ending-style:opacity-0",
)

type ClassProp = { class?: string }

type DialogVariant = "default" | "secondary"

// The header, body and footer read their dialog's variant from here rather
// than from a `group-data-[variant=…]` selector: dialogs render in place, so
// one opened from inside Settings (a secondary dialog) sits in its DOM, and a
// group selector would hand it the outer dialog's spacing.
const DialogVariantContext = createContext<() => DialogVariant>(() => "default")

function useSecondaryDialog(): () => boolean {
  const variant = useContext(DialogVariantContext)
  return () => variant() === "secondary"
}

function DialogRoot(props: ComponentProps<typeof DialogPrimitive>) {
  return <DialogPrimitive {...props} />
}

function DialogTrigger(props: ComponentProps<typeof DialogTriggerPrimitive>) {
  return <DialogTriggerPrimitive {...props} />
}

function DialogClose(props: ComponentProps<typeof DialogClosePrimitive>) {
  return <DialogClosePrimitive {...props} />
}

/**
 * A dialog opened above another modal dims the layer beneath it too — the
 * OAuth provider dialog over Settings, a delete alert over the clip viewer —
 * so every dialog renders its own backdrop, nested or not.
 */
function DialogOverlay(
  props: Omit<ComponentProps<typeof DialogBackdropPrimitive>, "class"> &
    ClassProp,
) {
  const rest = omit(props, "class")
  return (
    <DialogBackdropPrimitive
      data-name="dialog-overlay"
      class={cn(DIALOG_OVERLAY_CLASS_NAME, props.class)}
      {...rest}
    />
  )
}

type DialogContentProps = Omit<
  ComponentProps<typeof DialogContentPrimitive>,
  "class"
> &
  ClassProp & {
    showOverlay?: boolean
    disableZoom?: boolean
    centered?: boolean
    variant?: "default" | "secondary"
  }

function DialogContent(props: DialogContentProps) {
  const rest = omit(
    props,
    "class",
    "showOverlay",
    "disableZoom",
    "centered",
    "variant",
    "children",
  )
  const variant = (): DialogVariant => props.variant ?? "default"
  return (
    <>
      <Show when={props.showOverlay ?? true}>
        <DialogOverlay />
      </Show>
      <DialogContentPrimitive
        data-variant={variant()}
        class={cn(
          "group/dialog-content fixed z-50 overflow-hidden rounded-lg border border-border bg-surface text-foreground shadow-lg",
          "data-[variant=secondary]:rounded-xl data-[variant=secondary]:border-border/80 data-[variant=secondary]:shadow-[0_28px_90px_-38px_rgba(0,0,0,0.82)]",
          DIALOG_MOTION_CLASS_NAME,
          "outline-none",
          (props.centered ?? true) &&
            "top-1/2 left-1/2 w-full max-w-[440px] -translate-x-1/2 -translate-y-1/2",
          props.disableZoom
            ? "transition-opacity data-starting-style:opacity-0 data-ending-style:opacity-0"
            : "transition-[opacity,scale] data-starting-style:scale-95 data-starting-style:opacity-0 data-ending-style:scale-95 data-ending-style:opacity-0",
          props.class,
        )}
        {...rest}
      >
        {(state: DialogContentState) => (
          <DialogVariantContext value={variant}>
            {typeof props.children === "function"
              ? props.children(state)
              : props.children}
          </DialogVariantContext>
        )}
      </DialogContentPrimitive>
    </>
  )
}

function DialogViewportContent(props: DialogContentProps) {
  const rest = omit(props, "class")
  return (
    <DialogContent
      disableZoom
      class={cn(
        "h-[calc(100vh-32px)] w-[calc(100vw-32px)] max-w-none overflow-hidden rounded-[28px] p-0",
        "lg:h-[calc(100vh-48px)] lg:w-[calc(100vw-200px)]",
        props.class,
      )}
      {...rest}
    />
  )
}

function DialogHeader(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const rest = omit(props, "class")
  const secondary = useSecondaryDialog()
  return (
    <div
      data-slot="dialog-header"
      class={cn(
        "flex flex-col gap-1.5 px-6 pt-5",
        secondary() && "px-5 pt-4 sm:px-6",
        props.class,
      )}
      {...rest}
    />
  )
}

function DialogBody(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const rest = omit(props, "class")
  const secondary = useSecondaryDialog()
  return (
    <div
      data-slot="dialog-body"
      class={cn("px-6 py-4", secondary() && "px-5 sm:px-6", props.class)}
      {...rest}
    />
  )
}

function DialogFooter(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const rest = omit(props, "class")
  const secondary = useSecondaryDialog()
  return (
    <div
      data-slot="dialog-footer"
      class={cn(
        "flex items-center justify-end gap-2 px-6 pb-5",
        secondary() && "px-5 pb-4 sm:px-6",
        MODAL_FOOTER_BUTTON_CLASS_NAME,
        props.class,
      )}
      {...rest}
    />
  )
}

function DialogTitle(
  props: Omit<ComponentProps<typeof DialogTitlePrimitive>, "class"> & ClassProp,
) {
  const rest = omit(props, "class")
  return (
    <DialogTitlePrimitive
      class={cn(
        "text-lg leading-tight font-semibold tracking-[var(--tracking-tight)] text-foreground",
        props.class,
      )}
      {...rest}
    />
  )
}

function DialogDescription(
  props: Omit<ComponentProps<typeof DialogDescriptionPrimitive>, "class"> &
    ClassProp,
) {
  const rest = omit(props, "class")
  return (
    <DialogDescriptionPrimitive
      class={cn(
        "text-sm text-foreground-dim",
        "[&_a]:text-accent [&_a]:underline-offset-4 hover:[&_a]:underline",
        props.class,
      )}
      {...rest}
    />
  )
}

export {
  DialogRoot as Dialog,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogOverlay,
  DialogTitle,
  DialogTrigger,
  DialogViewportContent,
  DIALOG_MOTION_CLASS_NAME,
  DIALOG_OVERLAY_CLASS_NAME,
}
export type { DialogContentProps }
