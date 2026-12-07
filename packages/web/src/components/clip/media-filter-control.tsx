import { type MediaFilter } from "@alloy/contracts"
import { t } from "@alloy/i18n"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@alloy/ui/components/dropdown-menu"
import {
  CheckIcon,
  ClapperboardIcon,
  ImageIcon,
  LayersIcon,
} from "lucide-react"
import type { ReactNode } from "react"

import { ToolbarChipTrigger } from "./toolbar-controls"

/**
 * Narrows a page to clips, screenshots, or both. A chip like the visibility
 * and sort menus beside it, with the sidebar's icons for each kind, so the
 * toolbar reads as one set of controls.
 */
export function MediaFilterControl({
  value,
  onChange,
}: {
  value: MediaFilter
  onChange: (value: MediaFilter) => void
}) {
  const options: { key: MediaFilter; label: string; icon: ReactNode }[] = [
    { key: "all", label: t("All media"), icon: <LayersIcon /> },
    { key: "video", label: t("Clips"), icon: <ClapperboardIcon /> },
    { key: "image", label: t("Screenshots"), icon: <ImageIcon /> },
  ]
  const current = options.find((option) => option.key === value) ?? options[0]
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <ToolbarChipTrigger
            icon={current?.icon}
            label={current?.label}
            aria-label={t("Media type")}
            data-active={value !== "all" ? "" : undefined}
          />
        }
      />
      <DropdownMenuContent
        align="end"
        sideOffset={6}
        className="w-max! min-w-48! md:min-w-40!"
      >
        {options.map((option) => (
          <DropdownMenuItem
            key={option.key}
            className="w-full pr-8 text-left whitespace-nowrap"
            onClick={() => onChange(option.key)}
          >
            {option.icon}
            {option.label}
            {option.key === value ? (
              <CheckIcon className="absolute right-2.5" />
            ) : null}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
