import { t } from "@alloy/i18n"
import { AlloyLogo } from "@alloy/ui/components/alloy-logo"
import { Kbd } from "@alloy/ui/components/kbd"
import { useDocumentEvent } from "@alloy/ui/hooks/use-document-event"
import { mergeRefs } from "@alloy/ui/lib/merge-refs"
import { cn } from "@alloy/ui/lib/utils"
import { SearchIcon, XIcon } from "lucide-react"
import { useMemo, useRef, useState } from "react"
import type { ComponentProps, ReactNode } from "react"

function AppHeader({ className, ...props }: ComponentProps<"header">) {
  return (
    <header
      data-slot="app-header"
      className={cn(
        "relative grid min-w-0 grid-flow-col auto-cols-auto items-center gap-2 px-2 sm:gap-3 sm:px-5 md:gap-0 md:px-0",
        "[grid-template-columns:auto_minmax(0,1fr)]",
        // Desktop: left cluster / centered search / right cluster.
        "md:[grid-template-columns:var(--header-grid)]",
        "h-[var(--header-h)] border-b border-border bg-background",
        className,
      )}
      {...props}
    />
  )
}

function AppHeaderBrand({
  className,
  size = 28,
  showText = false,
  renderLogo,
  children,
  ...props
}: ComponentProps<"div"> & {
  size?: number
  showText?: boolean
  renderLogo?: (logo: ReactNode) => ReactNode
}) {
  const logo = (
    <AlloyLogo
      size={size}
      showText={showText}
      spacing={8}
      className="shrink-0"
      textClassName="max-md:hidden"
    />
  )

  return (
    <div
      data-slot="app-header-brand"
      className={cn(
        // pl-5 centres the 28px mark over the sidebar's item glyphs.
        "flex min-w-0 items-center justify-self-start md:pl-5",
        className,
      )}
      {...props}
    >
      {renderLogo ? renderLogo(logo) : logo}
      {children ? (
        // Extra controls (e.g. back/forward navigation) sit directly next to
        // the wordmark.
        <div className="flex items-center gap-1 pl-4">{children}</div>
      ) : null}
    </div>
  )
}

interface AppHeaderSearchProps extends Omit<
  ComponentProps<"input">,
  "size" | "type" | "children"
> {
  hint?: ReactNode
  icon?: ReactNode
  containerClassName?: string
  onClear?: () => void
  /** Accessible label for the clear button. Defaults to "Clear search". */
  clearAriaLabel?: string
  onInteractOutside?: () => void
  children?: ReactNode
}

function AppHeaderSearch({
  className,
  containerClassName,
  hint,
  icon,
  placeholder = t("Search clips and games..."),
  onClear,
  onBlur,
  onInteractOutside,
  clearAriaLabel = t("Clear search"),
  onFocus,
  value,
  children,
  ref,
  ...props
}: AppHeaderSearchProps) {
  const resolvedHint = hint ?? <DefaultSearchHint />
  const hasValue =
    onClear != null &&
    value != null &&
    !Array.isArray(value) &&
    String(value).length > 0
  const wrapperRef = useRef<HTMLDivElement | null>(null)
  const inputRef = useRef<HTMLInputElement | null>(null)
  const [expanded, setExpanded] = useState(false)
  const setInputRef = useMemo(() => mergeRefs(inputRef, ref), [ref])

  const collapse = () => {
    setExpanded(false)
    onInteractOutside?.()
  }

  useDocumentEvent(
    "pointerdown",
    (event) => {
      const target = event.target
      if (!(target instanceof Node)) return
      if (wrapperRef.current?.contains(target)) return

      // Blurring the input collapses through its onBlur handler.
      if (document.activeElement === inputRef.current) {
        inputRef.current?.blur()
        return
      }
      collapse()
    },
    true,
    expanded,
  )

  return (
    <div
      ref={wrapperRef}
      data-slot="app-header-search"
      data-expanded={expanded ? "true" : undefined}
      className={cn(
        "relative w-full min-w-0 justify-self-stretch",
        // Centred over the content area: the header has no gaps or padding on
        // wide screens, so the two tracks beside the search start and end on
        // the content area's edges. Equal margins keep it off the neighbours.
        "md:col-start-3 md:mx-3 md:w-auto",
        "max-sm:data-[expanded=true]:z-30",
        containerClassName,
      )}
    >
      <div className="group/search relative flex h-11 w-full items-center md:h-9">
        <span
          aria-hidden
          className={cn(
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
          {icon ?? <SearchIcon />}
        </span>
        <input
          ref={setInputRef}
          data-slot="app-header-search-input"
          placeholder={placeholder}
          value={value}
          onBlur={(event) => {
            const nextTarget = event.relatedTarget
            if (
              !(nextTarget instanceof Node) ||
              !wrapperRef.current?.contains(nextTarget)
            ) {
              collapse()
            }
            onBlur?.(event)
          }}
          onFocus={(event) => {
            setExpanded(true)
            onFocus?.(event)
          }}
          className={cn(
            "h-full w-full min-w-0 rounded-lg border border-border bg-surface pr-12 pl-10 md:pr-11 md:pl-9",
            "hover:border-border-strong hover:bg-surface-raised",
            "max-md:border-transparent",
            "text-base text-foreground placeholder:text-foreground-faint max-md:placeholder:text-foreground-muted md:text-sm",
            "transition-[border-color,background-color,box-shadow,border-radius] duration-[var(--duration-fast)] ease-[var(--ease-out)]",
            "outline-none",
            "focus:border-accent focus:bg-surface-raised",
            "focus:shadow-[0_0_0_3px_var(--accent-soft)]",
            className,
          )}
          {...props}
        />
        {hasValue ? (
          <button
            type="button"
            aria-label={clearAriaLabel}
            onPointerDown={(event) => {
              event.preventDefault()
              event.stopPropagation()
            }}
            onClick={(event) => {
              event.stopPropagation()
              onClear()
            }}
            className={cn(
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
        ) : resolvedHint ? (
          <Kbd className="absolute top-1/2 right-2 hidden -translate-y-1/2 sm:inline-flex">
            {resolvedHint}
          </Kbd>
        ) : null}
      </div>
      {children}
    </div>
  )
}

function isMacPlatform() {
  return /mac|iphone|ipad|ipod/i.test(globalThis.navigator?.platform ?? "")
}

function DefaultSearchHint() {
  return isMacPlatform() ? "⌘K" : t("Ctrl K")
}

/**
 * Header actions — right-aligned group for buttons, user chip, etc.
 */
function AppHeaderActions({ className, ...props }: ComponentProps<"div">) {
  return (
    <div
      data-slot="app-header-actions"
      className={cn(
        "flex items-center justify-self-end gap-1 md:col-start-4 md:pr-[var(--app-content-padding)]",
        className,
      )}
      {...props}
    />
  )
}

export { AppHeader, AppHeaderActions, AppHeaderBrand, AppHeaderSearch }
