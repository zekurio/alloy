import type { JSX } from "@solidjs/web"
import { children, For } from "solid-js"

import {
  Carousel,
  CarouselContent,
  CarouselItem,
  CarouselNext,
  CarouselPrevious,
} from "@/ui/components/carousel"
import { cn } from "@/ui/lib/utils"

const CHEVRON_CLASS = cn(
  "z-10 max-md:hidden rounded-none border-transparent bg-transparent",
  "text-foreground-muted shadow-none",
  "drop-shadow-[0_1px_2px_rgba(0,0,0,0.5)] transition-opacity",
  "hover:border-transparent hover:bg-transparent hover:text-foreground",
  "hover:shadow-none hover:drop-shadow-[0_1px_2px_rgba(0,0,0,0.5)]",
  "focus-visible:text-foreground",
  "md:pointer-events-none md:opacity-0",
  "md:group-hover:pointer-events-auto md:group-hover:opacity-100",
  "md:focus-visible:pointer-events-auto md:focus-visible:opacity-100",
  "[&_svg]:!size-4 [&_svg]:stroke-[2]",
)

/**
 * The carousel makes slides less than half in view inert and hidden from
 * screen readers. Embla never did, and a chip that shows at the faded edge
 * must stay clickable, so the attributes are dropped as they appear.
 */
function keepInteractive(slide: HTMLDivElement) {
  const strip = () => {
    if (slide.hasAttribute("inert")) slide.removeAttribute("inert")
    if (slide.hasAttribute("aria-hidden")) slide.removeAttribute("aria-hidden")
  }
  strip()
  new MutationObserver(strip).observe(slide, {
    attributes: true,
    attributeFilter: ["inert", "aria-hidden"],
  })
}

type FilterCarouselProps = {
  children?: JSX.Element
  class?: string
}

/** A horizontal rail of filter chips; each child becomes one slide. */
export function FilterCarousel(props: FilterCarouselProps) {
  const resolved = children(() => props.children)
  const slides = () => resolved.toArray().filter((child) => child != null)

  return (
    <Carousel
      class={cn("group", props.class)}
      opts={{ align: "start", dragFree: true }}
    >
      <CarouselContent class="-ml-2" edgeFade>
        <For each={slides()}>
          {(child) => (
            <CarouselItem class="basis-auto pl-2" ref={keepInteractive}>
              {child}
            </CarouselItem>
          )}
        </For>
      </CarouselContent>
      <CarouselPrevious
        variant="ghost"
        size="icon"
        class={cn("!left-2", CHEVRON_CLASS)}
      />
      <CarouselNext
        variant="ghost"
        size="icon"
        class={cn("!right-2", CHEVRON_CLASS)}
      />
    </Carousel>
  )
}
