import { type MediaFilter } from "@alloy/contracts"
import { t } from "@alloy/i18n"
import {
  SEGMENTED_TRACK_CLASS,
  segmentedItemClass,
} from "@alloy/ui/lib/segmented"

/**
 * Switches a page between clips, screenshots, or both. Every option stays
 * visible, so the page says which kind of media it shows without opening a
 * menu. Shares its look with the profile section switcher.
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
      className={SEGMENTED_TRACK_CLASS}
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
            className={segmentedItemClass(active)}
          >
            {option.label}
          </button>
        )
      })}
    </div>
  )
}
