import type { ComponentProps, JSX } from "@solidjs/web"
import {
  AlertDialog as AlertDialogPrimitive,
  AlertDialogBackdrop as AlertDialogBackdropPrimitive,
  AlertDialogClose as AlertDialogClosePrimitive,
  AlertDialogContent as AlertDialogContentPrimitive,
  AlertDialogDescription as AlertDialogDescriptionPrimitive,
  AlertDialogTitle as AlertDialogTitlePrimitive,
  AlertDialogTrigger as AlertDialogTriggerPrimitive,
} from "@ui-sdk/solid/alert-dialog"
import { omit } from "solid-js"

import { Button } from "@/ui/components/button"
import {
  DIALOG_MOTION_CLASS_NAME,
  DIALOG_OVERLAY_CLASS_NAME,
} from "@/ui/components/dialog"
import { cn } from "@/ui/lib/utils"

type ClassProp = { class?: string }

function AlertDialogRoot(props: ComponentProps<typeof AlertDialogPrimitive>) {
  return <AlertDialogPrimitive {...props} />
}

function AlertDialogTrigger(
  props: ComponentProps<typeof AlertDialogTriggerPrimitive>,
) {
  return <AlertDialogTriggerPrimitive {...props} />
}

function AlertDialogContent(
  props: Omit<ComponentProps<typeof AlertDialogContentPrimitive>, "class"> &
    ClassProp & {
      size?: "default" | "sm"
    },
) {
  const rest = omit(props, "class", "size")
  return (
    <>
      {/* An alert's backdrop is its own part, so it can't reuse DialogOverlay. */}
      <AlertDialogBackdropPrimitive
        data-name="dialog-overlay"
        class={DIALOG_OVERLAY_CLASS_NAME}
      />
      <AlertDialogContentPrimitive
        data-size={props.size ?? "default"}
        class={cn(
          "group/alert-dialog-content fixed top-1/2 left-1/2 z-50 grid w-full -translate-x-1/2 -translate-y-1/2 gap-4 rounded-xl border border-border/80 bg-popover p-4 text-popover-foreground shadow-[0_24px_80px_-16px_rgba(0,0,0,0.8)] outline-none data-[size=default]:max-w-xs data-[size=sm]:max-w-xs data-[size=default]:sm:max-w-sm",
          "transition-[opacity,scale] data-starting-style:scale-95 data-starting-style:opacity-0 data-ending-style:scale-95 data-ending-style:opacity-0",
          DIALOG_MOTION_CLASS_NAME,
          props.class,
        )}
        {...rest}
      />
    </>
  )
}

function AlertDialogHeader(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const rest = omit(props, "class")
  return (
    <div
      data-slot="alert-dialog-header"
      class={cn(
        "grid grid-rows-[auto_1fr] place-items-center gap-1.5 text-center group-data-[size=default]/alert-dialog-content:place-items-start group-data-[size=default]/alert-dialog-content:text-left",
        props.class,
      )}
      {...rest}
    />
  )
}

function AlertDialogFooter(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const rest = omit(props, "class")
  return (
    <div
      data-slot="alert-dialog-footer"
      class={cn(
        "grid grid-cols-2 gap-2 sm:flex sm:flex-row sm:justify-end",
        props.class,
      )}
      {...rest}
    />
  )
}

function AlertDialogTitle(
  props: Omit<ComponentProps<typeof AlertDialogTitlePrimitive>, "class"> &
    ClassProp,
) {
  const rest = omit(props, "class")
  return (
    <AlertDialogTitlePrimitive
      class={cn("font-heading text-base font-medium", props.class)}
      {...rest}
    />
  )
}

function AlertDialogDescription(
  props: Omit<ComponentProps<typeof AlertDialogDescriptionPrimitive>, "class"> &
    ClassProp,
) {
  const rest = omit(props, "class")
  return (
    <AlertDialogDescriptionPrimitive
      class={cn(
        "text-sm text-balance text-muted-foreground md:text-pretty *:[a]:underline *:[a]:underline-offset-3 *:[a]:hover:text-foreground",
        props.class,
      )}
      {...rest}
    />
  )
}

/**
 * The confirming answer. A plain button, as in the legacy design system: it
 * doesn't close the alert, so the caller closes it once the action is done.
 */
function AlertDialogAction(props: ComponentProps<typeof Button>) {
  return <Button data-slot="alert-dialog-action" {...props} />
}

type ButtonStyleProps = Pick<ComponentProps<typeof Button>, "variant" | "size">

function AlertDialogCancel(
  props: ComponentProps<typeof AlertDialogClosePrimitive> & ButtonStyleProps,
) {
  const rest = omit(props, "variant", "size")
  return (
    <AlertDialogClosePrimitive
      render={(closeProps) => (
        <Button
          {...closeProps}
          variant={props.variant ?? "outline"}
          size={props.size ?? "default"}
        />
      )}
      {...rest}
    />
  )
}

export {
  AlertDialogRoot as AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
}
