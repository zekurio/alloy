import { t } from "@alloy/i18n"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@alloy/ui/components/dropdown-menu"
import {
  CheckIcon,
  GlobeIcon,
  GlobeLockIcon,
  Link2Icon,
  LockIcon,
} from "lucide-react"
import type { ReactNode } from "react"

import { ToolbarChipTrigger } from "@/components/clip/toolbar-controls"

import type { LibraryVisibility } from "./library-entries"

const OPTIONS: ReadonlyArray<{
  key: LibraryVisibility
  label: string
  icon: ReactNode
}> = [
  { key: "any", label: t("Any visibility"), icon: <GlobeLockIcon /> },
  { key: "public", label: t("Public"), icon: <GlobeIcon /> },
  { key: "unlisted", label: t("Unlisted"), icon: <Link2Icon /> },
  { key: "private", label: t("Private"), icon: <LockIcon /> },
]

/**
 * Narrows the library to uploads with one visibility, with the same icons as
 * the thumbnail tags, so finding what's still unlisted or private takes one
 * pick.
 */
export function LibraryVisibilityFilter({
  value,
  onChange,
}: {
  value: LibraryVisibility
  onChange: (value: LibraryVisibility) => void
}) {
  const current = OPTIONS.find((option) => option.key === value) ?? OPTIONS[0]
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <ToolbarChipTrigger
            icon={current?.icon}
            label={current?.label}
            aria-label={t("Visibility")}
            data-active={value !== "any" ? "" : undefined}
          />
        }
      />
      <DropdownMenuContent
        align="end"
        sideOffset={6}
        className="w-max! min-w-48! md:min-w-40!"
      >
        {OPTIONS.map((option) => (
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
