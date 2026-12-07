import { cn } from "@alloy/ui/lib/utils"

/**
 * One segmented control for every "pick one view" switch (media type,
 * profile sections), so they all read as the same control: a sunken track
 * with the selected option in the same accent tint as an active filter chip,
 * so one toolbar never shows two kinds of "selected".
 */
export const SEGMENTED_TRACK_CLASS =
  "inline-flex h-8 max-w-full shrink-0 items-center gap-0.5 overflow-x-auto rounded-full border border-border bg-surface-sunken p-0.5"

export function segmentedItemClass(active: boolean, className?: string) {
  return cn(
    "inline-flex h-[26px] shrink-0 items-center gap-1.5 rounded-full px-3 text-sm whitespace-nowrap",
    "transition-[color,background-color,box-shadow] duration-[var(--duration-fast)] ease-[var(--ease-out)]",
    "outline-none focus-visible:ring-2 focus-visible:ring-ring",
    active
      ? "bg-accent-soft font-semibold text-accent"
      : "font-medium text-foreground-dim hover:text-foreground",
    className,
  )
}
