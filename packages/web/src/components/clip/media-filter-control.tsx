import { type MediaFilter } from "@alloy/contracts"
import { t } from "@alloy/i18n"
import { cn } from "@alloy/ui/lib/utils"

/**
 * Switches a page between clips, screenshots, or both. Every option stays
 * visible, so the page says which kind of media it shows without opening a
 * menu, and the selected one uses the same accent as the filter chips.
 */
export function MediaFilterControl({
  value,
  onChange,
}: {
  value: MediaFilter
  onChange: (value: MediaFilter) => void
}) {
  const options: { key: MediaFilter; label: string }[] = [
    { key: "all", label: t("All") },
    { key: "video", label: t("Clips") },
    { key: "image", label: t("Screenshots") },
  ]
  return (
    <div
      role="radiogroup"
      aria-label={t("Media type")}
      className="bg-surface inline-flex h-8 shrink-0 items-center gap-0.5 rounded-full p-0.5"
    >
      {options.map((option) => {
        const active = option.key === value
        return (
          <button
            key={option.key}
            type="button"
            role="radio"
            aria-checked={active}
            onClick={() => onChange(option.key)}
            className={cn(
              "h-7 rounded-full px-3 text-sm font-medium transition-colors",
              "focus-visible:ring-ring focus-visible:ring-2 focus-visible:outline-none",
              active
                ? "bg-accent-soft text-accent font-semibold"
                : "text-foreground-dim hover:text-foreground",
            )}
          >
            {option.label}
          </button>
        )
      })}
    </div>
  )
}
