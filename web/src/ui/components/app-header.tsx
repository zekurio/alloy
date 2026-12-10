import { t } from "@alloy/i18n"
import type { ComponentProps, JSX } from "@solidjs/web"
import { children, createEffect, createSignal, omit, Show } from "solid-js"

import { AlloyLogo } from "@/ui/components/alloy-logo"
import { Kbd } from "@/ui/components/kbd"
import { SearchIcon, XIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

function AppHeader(props: ComponentProps<"header">) {
  const rest = omit(props, "class")
  return (
    <header
      data-slot="app-header"
      class={cn(
        "relative grid min-w-0 grid-flow-col auto-cols-auto items-center gap-2 px-2 sm:gap-3 sm:px-5 md:gap-0 md:px-0",
        "[grid-template-columns:auto_minmax(0,1fr)]",
        // Desktop: left cluster / centered search / right cluster.
        "md:[grid-template-columns:var(--header-grid)]",
        "h-[var(--header-h)] border-b border-border bg-background",
        props.class,
      )}
      {...rest}
    />
  )
}

type AppHeaderBrandProps = ComponentProps<"div"> & {
  size?: number
  showText?: boolean
  /** Wraps the logo, e.g. in a home link. */
  renderLogo?: (logo: JSX.Element) => JSX.Element
}

function AppHeaderBrand(props: AppHeaderBrandProps) {
  const rest = omit(
    props,
    "class",
    "size",
    "showText",
    "renderLogo",
    "children",
  )
  const extra = children(() => props.children)
  const logo = () => (
    <AlloyLogo
      size={props.size ?? 28}
      showText={props.showText ?? false}
      spacing={8}
      class="shrink-0"
      textClassName="max-md:hidden"
    />
  )

  return (
    <div
      data-slot="app-header-brand"
      class={cn(
        // pl-5 centres the 28px mark over the sidebar's item glyphs.
        "flex min-w-0 items-center justify-self-start md:min-w-max md:pl-5",
        props.class,
      )}
      {...rest}
    >
      {props.renderLogo ? props.renderLogo(logo()) : logo()}
      <Show when={extra.toArray().length > 0}>
        {/* Extra controls (e.g. back/forward navigation) sit directly next to
            the wordmark. */}
        <div class="flex items-center gap-1 pl-4">{extra()}</div>
      </Show>
    </div>
  )
}

interface AppHeaderSearchProps extends Omit<
  ComponentProps<"input">,
  "size" | "type" | "children"
> {
  hint?: JSX.Element
  icon?: JSX.Element
  containerClass?: string
  onClear?: () => void
  /** Accessible label for the clear button. Defaults to "Clear search". */
  clearAriaLabel?: string
  onInteractOutside?: () => void
  children?: JSX.Element
}

function AppHeaderSearch(props: AppHeaderSearchProps) {
  const rest = omit(
    props,
    "class",
    "containerClass",
    "hint",
    "icon",
    "placeholder",
    "onClear",
    "onBlur",
    "onInteractOutside",
    "clearAriaLabel",
    "onFocus",
    "value",
    "children",
    "ref",
  )
  const hasValue = () =>
    props.onClear != null &&
    props.value != null &&
    String(props.value).length > 0
  const hint = () => props.hint ?? defaultSearchHint()
  let wrapper: HTMLDivElement | undefined
  let input: HTMLInputElement | undefined
  const [expanded, setExpanded] = createSignal(false)

  const collapse = () => {
    setExpanded(false)
    props.onInteractOutside?.()
  }

  // Only listen while expanded, so idle headers cost nothing per click.
  createEffect(expanded, (on) => {
    if (!on) return
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target
      if (!(target instanceof Node)) return
      if (wrapper?.contains(target)) return

      // Blurring the input collapses through its onBlur handler.
      if (document.activeElement === input) {
        input?.blur()
        return
      }
      collapse()
    }
    document.addEventListener("pointerdown", onPointerDown, true)
    return () =>
      document.removeEventListener("pointerdown", onPointerDown, true)
  })

  return (
    <div
      ref={(el) => (wrapper = el)}
      data-slot="app-header-search"
      data-expanded={expanded() ? "true" : undefined}
      class={cn(
        "relative w-full min-w-0 justify-self-stretch",
        // Centred on the window between two equal tracks. Equal margins keep
        // it off the neighbours without moving its centre.
        "md:col-start-2 md:mx-3 md:w-auto",
        "max-sm:data-[expanded=true]:z-30",
        props.containerClass,
      )}
    >
      <div class="group/search relative flex h-11 w-full items-center md:h-9">
        <span
          aria-hidden="true"
          class={cn(
            "pointer-events-none absolute top-1/2 left-3 z-10 -translate-y-1/2 md:left-3",
            // Leading icon picks up the accent colour while the input is
            // focused — another visual cue the field is active. On mobile the
            // input sits on a transparent surface, so lift the resting glyph a
            // step brighter to stay legible against the dark header.
            "text-foreground-dim max-md:text-foreground-muted [&_svg]:size-5 md:[&_svg]:size-4",
            "transition-colors duration-[var(--duration-fast)] ease-[var(--ease-out)]",
            "group-focus-within/search:text-accent",
          )}
        >
          {props.icon ?? <SearchIcon />}
        </span>
        <input
          ref={[(el: HTMLInputElement) => (input = el), props.ref]}
          data-slot="app-header-search-input"
          placeholder={props.placeholder ?? t("Search clips and games...")}
          value={props.value}
          onBlur={(event) => {
            const nextTarget = event.relatedTarget
            if (
              !(nextTarget instanceof Node) ||
              !wrapper?.contains(nextTarget)
            ) {
              collapse()
            }
            callHandler(props.onBlur, event)
          }}
          onFocus={(event) => {
            setExpanded(true)
            callHandler(props.onFocus, event)
          }}
          class={cn(
            "h-full w-full min-w-0 rounded-lg border border-border bg-surface pr-12 pl-10 md:pr-11 md:pl-9",
            "hover:border-border-strong hover:bg-surface-raised",
            "max-md:border-transparent",
            "text-base text-foreground placeholder:text-foreground-faint max-md:placeholder:text-foreground-muted md:text-sm",
            "transition-[border-color,background-color,box-shadow,border-radius] duration-[var(--duration-fast)] ease-[var(--ease-out)]",
            "outline-none",
            "focus:border-accent focus:bg-surface-raised",
            "focus:shadow-[0_0_0_3px_var(--accent-soft)]",
            props.class,
          )}
          {...rest}
        />
        <Show
          when={hasValue()}
          fallback={
            <Show when={hint()}>
              <Kbd class="absolute top-1/2 right-2 hidden -translate-y-1/2 sm:inline-flex">
                {hint()}
              </Kbd>
            </Show>
          }
        >
          <button
            type="button"
            aria-label={props.clearAriaLabel ?? t("Clear search")}
            onPointerDown={(event) => {
              event.preventDefault()
              event.stopPropagation()
            }}
            onClick={(event) => {
              event.stopPropagation()
              props.onClear?.()
            }}
            class={cn(
              "absolute top-1/2 right-1.5 -translate-y-1/2",
              "grid size-8 place-items-center rounded-sm md:size-6",
              // Brand-blue-aware hover: soft fill from the accent family
              // instead of the off-white the native browser X paints.
              "text-foreground-faint",
              "transition-colors duration-[var(--duration-fast)] ease-[var(--ease-out)]",
              "hover:text-accent",
              "focus-visible:bg-accent-soft focus-visible:text-accent",
              "focus-visible:ring-2 focus-visible:ring-accent-border focus-visible:outline-none",
              "[&_svg]:size-4 md:[&_svg]:size-3",
            )}
          >
            <XIcon />
          </button>
        </Show>
      </div>
      {props.children}
    </div>
  )
}

type InputFocusEvent = FocusEvent & {
  currentTarget: HTMLInputElement
  target: HTMLInputElement
}

/** Calls a focus handler prop in either of Solid's handler forms. */
function callHandler(
  handler: JSX.FocusEventHandlerUnion<HTMLInputElement, FocusEvent> | undefined,
  event: InputFocusEvent,
) {
  if (typeof handler === "function") handler(event)
  else if (handler) handler[0](handler[1], event)
}

function isMacPlatform() {
  return /mac|iphone|ipad|ipod/i.test(globalThis.navigator?.platform ?? "")
}

function defaultSearchHint() {
  return isMacPlatform() ? "⌘K" : t("Ctrl K")
}

/**
 * Header actions — right-aligned group for buttons, user chip, etc.
 */
function AppHeaderActions(props: ComponentProps<"div">) {
  const rest = omit(props, "class")
  return (
    <div
      data-slot="app-header-actions"
      class={cn(
        "flex items-center justify-self-end gap-1 md:col-start-3 md:pr-[var(--app-content-padding)]",
        props.class,
      )}
      {...rest}
    />
  )
}

export { AppHeader, AppHeaderActions, AppHeaderBrand, AppHeaderSearch }
