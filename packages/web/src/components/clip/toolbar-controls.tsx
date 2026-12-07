import { Chip } from "@alloy/ui/components/chip"
import { cn } from "@alloy/ui/lib/utils"
import { ChevronDownIcon } from "lucide-react"
import type { ComponentProps, ReactNode } from "react"

/** Uppercase label rendered before a toolbar trigger (e.g. "Sort", "Game"). */
export const filterLabelClass =
  "inline-flex h-7 items-center pr-0.5 text-2xs leading-3 font-semibold tracking-wide text-foreground-faint uppercase"

/** The pill every toolbar control shares, so menus and toggles match. */
const TOOLBAR_CHIP_CLASS = cn(
  // Same pill as the filter chips beside it, so both ends of the
  // toolbar read as one set of controls.
  "h-9 w-auto max-w-[10rem] min-w-0 justify-start gap-2 px-3 text-sm leading-4 font-medium text-foreground-muted hover:text-foreground",
  "max-md:gap-1 max-md:px-2.5",
  "[&_svg:not([class*='size-'])]:size-[18px]",
  "md:h-8 md:max-w-[10rem] md:gap-1.5 md:px-2.5 md:text-sm md:leading-4",
  "md:[&_svg:not([class*='size-'])]:size-4",
)

/**
 * A toolbar action in the same pill as the menus, such as Library's Select.
 * On mobile the label is visually hidden, like the menus'.
 */
export function ToolbarChipButton({
  icon,
  label,
  className,
  ...props
}: ComponentProps<typeof Chip> & {
  icon?: ReactNode
  label: ReactNode
}) {
  return (
    <Chip className={cn(TOOLBAR_CHIP_CLASS, className)} {...props}>
      {icon}
      <span className="min-w-0 flex-1 truncate text-left max-md:sr-only">
        {label}
      </span>
    </Chip>
  )
}

/**
 * Compact chip trigger for the sort dropdown, showing the active option's icon
 * + label and a trailing chevron. On mobile the label is visually hidden (kept
 * for a11y) so crowded toolbars render the trigger icon-only.
 */
export function ToolbarChipTrigger({
  icon,
  label,
  className,
  ...props
}: ComponentProps<typeof Chip> & {
  icon?: ReactNode
  label?: ReactNode
}) {
  return (
    <Chip className={cn(TOOLBAR_CHIP_CLASS, className)} {...props}>
      {icon}
      <span className="min-w-0 flex-1 truncate text-left max-md:sr-only">
        {label}
      </span>
      <ChevronDownIcon className="size-3.5" />
    </Chip>
  )
}
