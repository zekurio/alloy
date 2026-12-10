import { t } from "@alloy/i18n"
import type { ComponentProps, JSX } from "@solidjs/web"
import {
  Carousel as CarouselRoot,
  CarouselContent as CarouselContentPart,
  CarouselItem as CarouselItemPart,
  CarouselNext as CarouselNextPart,
  CarouselPrevious as CarouselPreviousPart,
  CarouselViewport,
  createCarouselController,
} from "@ui-sdk/solid/carousel"
import type { CarouselAlign } from "@ui-sdk/solid/carousel"
import {
  createContext,
  createSignal,
  merge,
  omit,
  onSettled,
  useContext,
} from "solid-js"
import type { Accessor } from "solid-js"

import { ChevronLeftIcon, ChevronRightIcon } from "@/ui/icons"
import { buttonVariants } from "@/ui/lib/button-variants"
import type { VariantProps } from "@/ui/lib/cva"
import { cn } from "@/ui/lib/utils"

/**
 * The scrolling options callers set, named as they were under Embla. The
 * slides scroll natively with CSS scroll snapping.
 */
type CarouselOptions = {
  /** Where a slide lines up in the viewport. */
  align?: CarouselAlign
  /** Swipes and drags coast to wherever they stop instead of a slide. */
  dragFree?: boolean
  /** Wrap from the last slide to the first and back. */
  loop?: boolean
  /** A fast swipe can pass over slides. */
  skipSnaps?: boolean
}

type CarouselContextValue = {
  canScrollPrev: Accessor<boolean>
  canScrollNext: Accessor<boolean>
  /** True once the slides have been measured. */
  settled: Accessor<boolean>
}

const CarouselContext = createContext<CarouselContextValue>()

/** A div's props, with the `style` forms the UI SDK parts accept. */
type DivProps = Omit<ComponentProps<"div">, "style"> & {
  style?: JSX.CSSProperties | string
}

/** Horizontal carousel with arrow-key and edge-button navigation. */
function Carousel(props: DivProps & { opts?: CarouselOptions }) {
  const rest = omit(props, "opts", "class", "children")
  const controller = createCarouselController()
  const [canScrollPrev, setCanScrollPrev] = createSignal(false)
  const [canScrollNext, setCanScrollNext] = createSignal(false)
  const [settled, setSettled] = createSignal(false)

  onSettled(() => {
    let alive = true
    const update = () => {
      if (!alive) return
      setCanScrollPrev(controller.canPrevious())
      setCanScrollNext(controller.canNext())
      // The page count is null until the first measurement, so the controls
      // stay hidden instead of flashing in on mount.
      setSettled(controller.getPageCount() !== null)
    }
    update()
    // The controller also notifies while its root is being disposed; a signal
    // write there would land inside the owner being torn down, so the update
    // runs a microtask later and is dropped once this carousel is gone.
    const unsubscribe = controller.subscribe(() => queueMicrotask(update))
    return () => {
      alive = false
      unsubscribe()
    }
  })

  return (
    <CarouselContext value={{ canScrollPrev, canScrollNext, settled }}>
      <CarouselRoot
        controller={controller}
        align={props.opts?.align}
        dragFree={props.opts?.dragFree}
        loop={props.opts?.loop}
        skipSnaps={props.opts?.skipSnaps}
        class={cn("relative", props.class)}
        {...rest}
      >
        {props.children}
      </CarouselRoot>
    </CarouselContext>
  )
}

/** Edge fade masks: soften clipped slides at whichever edges can scroll. */
const FADE_BOTH =
  "[mask-image:linear-gradient(to_right,transparent,black_2rem,black_calc(100%-2rem),transparent)]"
const FADE_LEFT =
  "[mask-image:linear-gradient(to_right,transparent,black_2rem)]"
const FADE_RIGHT =
  "[mask-image:linear-gradient(to_right,black_calc(100%-2rem),transparent)]"

function edgeFadeClass(canScrollPrev: boolean, canScrollNext: boolean) {
  if (canScrollPrev && canScrollNext) return FADE_BOTH
  if (canScrollPrev) return FADE_LEFT
  if (canScrollNext) return FADE_RIGHT
  return undefined
}

function CarouselContent(
  props: DivProps & {
    /** Fade out clipped slides at scrollable edges instead of hard-cutting. */
    edgeFade?: boolean
  },
) {
  const carousel = useContext(CarouselContext)
  const rest = omit(props, "class", "edgeFade")

  return (
    <CarouselViewport
      class={cn(
        "[transform:translateZ(0)] [contain:paint] [backface-visibility:hidden] [scrollbar-width:none] [&::-webkit-scrollbar]:hidden",
        props.edgeFade &&
          edgeFadeClass(carousel.canScrollPrev(), carousel.canScrollNext()),
      )}
    >
      <CarouselContentPart
        class={cn(
          "-ml-4 flex [transform:translateZ(0)] [backface-visibility:hidden]",
          props.class,
        )}
        {...rest}
      />
    </CarouselViewport>
  )
}

function CarouselItem(props: DivProps) {
  const rest = omit(props, "class")
  return (
    <CarouselItemPart
      class={cn(
        "relative isolate min-w-0 shrink-0 grow-0 basis-full pl-4 [transform:translateZ(0)] [contain:paint] [backface-visibility:hidden]",
        props.class,
      )}
      {...rest}
    />
  )
}

/**
 * The button's props. `onClick` takes the plain DOM handler form, since the
 * carousel part, not the button, runs it.
 */
type CarouselControlProps = Omit<
  ComponentProps<typeof CarouselPreviousPart>,
  "class" | "children"
> &
  VariantProps<typeof buttonVariants> & { class?: string }

/**
 * Props for a Previous or Next part, styled as the design-system button.
 * The part renders its own `<button>` so it keeps its `data-slot`; wrapping
 * `Button` would nest a second primitive that claims `data-slot="button"`.
 * It hides at its end and until the slides are measured.
 */
function controlProps(
  props: CarouselControlProps,
  direction: "previous" | "next",
) {
  const carousel = useContext(CarouselContext)
  const rest = omit(props, "class", "size", "variant")
  const previous = direction === "previous"

  return merge(rest, {
    get "data-variant"() {
      return props.variant ?? "outline"
    },
    get class() {
      return cn(
        buttonVariants({
          variant: props.variant ?? "outline",
          size: props.size ?? "icon-sm",
        }),
        "absolute top-1/2 -translate-y-1/2 touch-manipulation rounded-full",
        // At its end the control is `aria-disabled` and stays focusable;
        // it hides as the old `disabled` button did.
        "data-disabled:pointer-events-none data-disabled:hidden",
        previous ? "left-2" : "right-2",
        !carousel.settled() && "!hidden",
        props.class,
      )
    },
    get children() {
      return (
        <>
          {previous ? <ChevronLeftIcon /> : <ChevronRightIcon />}
          <span class="sr-only">
            {previous ? t("Previous slide") : t("Next slide")}
          </span>
        </>
      )
    },
  })
}

function CarouselPrevious(props: CarouselControlProps) {
  return <CarouselPreviousPart {...controlProps(props, "previous")} />
}

function CarouselNext(props: CarouselControlProps) {
  return <CarouselNextPart {...controlProps(props, "next")} />
}

export {
  Carousel,
  CarouselContent,
  CarouselItem,
  CarouselNext,
  CarouselPrevious,
}
