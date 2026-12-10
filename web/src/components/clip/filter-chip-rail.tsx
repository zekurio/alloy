import type { ComponentProps, JSX } from "@solidjs/web"
import { For, omit, Show } from "solid-js"

import { FilterCarousel } from "@/components/filter-carousel"
import { Chip } from "@/ui/components/chip"
import { cn } from "@/ui/lib/utils"

export type FilterChipOption<K extends string> = {
  key: K
  label: string
  /** Leading visual (GameIcon/GlobeIcon/BanIcon). */
  icon?: JSX.Element
}

/**
 * Renders a chip as another element, usually a link: spread `props` on it.
 *
 *   (props) => <a {...props} href={href} />
 */
export type FilterChipRender = (props: ComponentProps<"a">) => JSX.Element

/** The chip's props for a link: everything but the button's `type`. */
function chipLinkProps(props: ComponentProps<"button">): ComponentProps<"a"> {
  const rest = omit(props, "type")
  // SAFETY: Chip passes only global attributes (class, data-*, children and
  // handlers that read no button-only members), all valid on an anchor.
  return rest as ComponentProps<"a">
}

const responsiveChipClass = cn(
  "h-9 px-3 text-sm leading-4",
  "[&_svg:not([class*='size-'])]:size-[18px] [&_[data-slot=game-icon]]:size-[18px]",
  "md:h-8 md:px-2.5 md:text-sm md:leading-4",
  "md:[&_svg:not([class*='size-'])]:size-4 md:[&_[data-slot=game-icon]]:size-4",
)

/**
 * The router marks every link to the current path `data-active`, query
 * ignored, so on a link chip the chip's own `data-active` look would light up
 * every chip of the rail. Link chips show their state through an
 * `aria-current` set here instead (the router leaves an authored one alone).
 */
const linkChipClass = cn(
  responsiveChipClass,
  "data-active:border-border data-active:bg-surface data-active:text-foreground-muted",
  "data-active:hover:border-border-strong data-active:hover:bg-surface-raised data-active:hover:text-foreground",
  "aria-[current=page]:border-transparent! aria-[current=page]:bg-border-strong! aria-[current=page]:text-foreground!",
)

/** Label text: on mobile only the active chip keeps its visible label. */
function ChipLabel(props: { active: boolean; children: JSX.Element }) {
  // sr-only (not hidden) keeps the label in the accessible name.
  return (
    <span class={props.active ? undefined : "max-md:sr-only"}>
      {props.children}
    </span>
  )
}

type FilterChipRailProps<K extends string> = {
  options: ReadonlyArray<FilterChipOption<K>>
  activeKey: K
  /** Defaults to "min-w-0 flex-1" so the rail fills the toolbar row. */
  class?: string
  onSelect?: (key: K) => void
  /** Renders each chip as a link (see `FilterChipRender`). */
  renderOptionLink?: (
    option: FilterChipOption<K>,
    active: boolean,
  ) => FilterChipRender
}

export function FilterChipRail<K extends string>(
  props: FilterChipRailProps<K>,
): JSX.Element {
  return (
    <FilterCarousel class={cn("min-w-0 flex-1", props.class)}>
      <For each={props.options} keyed={(option) => option.key}>
        {(option) => {
          const active = () => option().key === props.activeKey
          const content = () => (
            <>
              {option().icon}
              <ChipLabel active={active()}>{option().label}</ChipLabel>
            </>
          )
          return (
            <Show
              when={props.renderOptionLink}
              fallback={
                <Chip
                  class={responsiveChipClass}
                  data-active={active() ? "true" : undefined}
                  onClick={() => props.onSelect?.(option().key)}
                >
                  {content()}
                </Chip>
              }
            >
              {(renderOptionLink) => (
                <Chip
                  class={linkChipClass}
                  aria-current={active() ? "page" : undefined}
                  render={(chipProps) =>
                    renderOptionLink()(option(), active())(
                      chipLinkProps(chipProps),
                    )
                  }
                >
                  {content()}
                </Chip>
              )}
            </Show>
          )
        }}
      </For>
    </FilterCarousel>
  )
}
