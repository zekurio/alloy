import type { ComponentProps, JSX } from "@solidjs/web"
import {
  createContext,
  createMemo,
  createSignal,
  omit,
  Show,
  useContext,
} from "solid-js"

import {
  Dialog,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/ui/components/dialog"
import {
  Drawer,
  DrawerClose,
  DrawerContent,
  DrawerDescription,
  DrawerFooter,
  DrawerHandle,
  DrawerTitle,
  DrawerTrigger,
} from "@/ui/components/drawer"
import { useIsMobile } from "@/ui/hooks/use-mobile"
import { cn } from "@/ui/lib/utils"

const ResponsiveDialogContext = createContext<() => boolean>(() => false)

function useIsResponsiveMobile() {
  return useContext(ResponsiveDialogContext)
}

function ResponsiveDialog(props: {
  open: boolean
  onOpenChange: (open: boolean) => void
  children: JSX.Element
}) {
  const viewportMobile = useIsMobile()
  // Whether the popup is on screen, including its exit animation.
  const [shown, setShown] = createSignal(false)
  // Swapping Drawer and Dialog remounts the content and drops whatever the
  // user typed, so a dialog keeps the layout it opened with until it has
  // finished closing.
  const isMobile = createMemo((held?: boolean) => {
    const live = viewportMobile()
    if ((props.open || shown()) && held !== undefined) return held
    return live
  })

  return (
    <ResponsiveDialogContext value={isMobile}>
      <Show
        when={isMobile()}
        fallback={
          <Dialog
            open={props.open}
            onOpenChange={(next) => props.onOpenChange(next)}
            onOpenChangeComplete={setShown}
          >
            {props.children}
          </Dialog>
        }
      >
        <Drawer
          open={props.open}
          onOpenChange={(next) => props.onOpenChange(next)}
          onOpenChangeComplete={setShown}
        >
          {props.children}
        </Drawer>
      </Show>
    </ResponsiveDialogContext>
  )
}

function ResponsiveDialogContent(props: {
  class?: string
  children: JSX.Element
  variant?: "default" | "secondary"
  style?: JSX.CSSProperties
}) {
  const isMobile = useIsResponsiveMobile()

  return (
    <Show
      when={isMobile()}
      fallback={
        <DialogContent
          variant={props.variant ?? "default"}
          class={props.class}
          style={props.style}
        >
          {props.children}
        </DialogContent>
      }
    >
      <DrawerContent
        class={cn(
          "max-h-[92dvh] border-t-white/[0.08] bg-surface text-foreground",
          "[&>form]:flex [&>form]:min-h-0 [&>form]:flex-1 [&>form]:flex-col",
          props.class,
        )}
        style={props.style}
      >
        <DrawerHandle />
        {props.children}
      </DrawerContent>
    </Show>
  )
}

function ResponsiveDialogHeader(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const isMobile = useIsResponsiveMobile()
  const rest = omit(props, "class")

  return (
    <Show when={isMobile()} fallback={<DialogHeader {...props} />}>
      <div
        data-slot="responsive-dialog-header"
        class={cn("flex flex-col gap-0.5 px-4 pt-4 pb-4", props.class)}
        {...rest}
      />
    </Show>
  )
}

function ResponsiveDialogBody(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const isMobile = useIsResponsiveMobile()
  const rest = omit(props, "class")

  return (
    <Show when={isMobile()} fallback={<DialogBody {...props} />}>
      <div
        data-slot="responsive-dialog-body"
        class={cn("min-h-0 flex-1 overflow-y-scroll px-4 py-4", props.class)}
        {...rest}
      />
    </Show>
  )
}

function ResponsiveDialogFooter(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const isMobile = useIsResponsiveMobile()
  const rest = omit(props, "class")

  return (
    <Show when={isMobile()} fallback={<DialogFooter {...props} />}>
      <DrawerFooter
        class={cn("flex-row justify-end gap-2 [&>button]:flex-1", props.class)}
        {...rest}
      />
    </Show>
  )
}

function ResponsiveDialogTitle(props: ComponentProps<typeof DialogTitle>) {
  const isMobile = useIsResponsiveMobile()
  const rest = omit(props, "class")

  return (
    <Show when={isMobile()} fallback={<DialogTitle {...props} />}>
      <DrawerTitle
        class={cn(
          "text-lg leading-tight font-semibold tracking-[var(--tracking-tight)] text-foreground",
          props.class,
        )}
        {...rest}
      />
    </Show>
  )
}

function ResponsiveDialogDescription(
  props: ComponentProps<typeof DialogDescription>,
) {
  const isMobile = useIsResponsiveMobile()
  const rest = omit(props, "class")

  // On mobile drawers we suppress the description to keep
  // the header clean (title-only, left-aligned).
  return (
    <Show when={isMobile()} fallback={<DialogDescription {...props} />}>
      <DrawerDescription class="sr-only" {...rest} />
    </Show>
  )
}

// `controller` differs between the two (a drawer's also drives snap points),
// so neither is offered here.
function ResponsiveDialogTrigger(
  props: Omit<ComponentProps<typeof DialogTrigger>, "controller">,
) {
  const isMobile = useIsResponsiveMobile()
  return (
    <Show when={isMobile()} fallback={<DialogTrigger {...props} />}>
      <DrawerTrigger {...props} />
    </Show>
  )
}

function ResponsiveDialogClose(props: ComponentProps<typeof DialogClose>) {
  const isMobile = useIsResponsiveMobile()
  return (
    <Show when={isMobile()} fallback={<DialogClose {...props} />}>
      <DrawerClose {...props} />
    </Show>
  )
}

export {
  ResponsiveDialog,
  ResponsiveDialogBody,
  ResponsiveDialogClose,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogFooter,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
  ResponsiveDialogTrigger,
}
