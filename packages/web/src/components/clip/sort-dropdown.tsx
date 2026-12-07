import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@alloy/ui/components/dropdown-menu"
import { cn } from "@alloy/ui/lib/utils"
import {
  ArrowDownUpIcon,
  CheckIcon,
  Clock3Icon,
  EyeIcon,
  HistoryIcon,
  SparklesIcon,
  TrophyIcon,
} from "lucide-react"
import type { ReactElement, ReactNode } from "react"

import { filterLabelClass, ToolbarChipTrigger } from "./toolbar-controls"

export type SortDropdownOption<K extends string> = {
  key: K
  label: string
  icon?: ReactNode
}

type SortDropdownProps<K extends string> = {
  /** Optional uppercase label rendered before the trigger (e.g. "Sort"). */
  label?: string
  value: K
  options: ReadonlyArray<SortDropdownOption<K>>
  contentClassName?: string
  /**
   * Render the navigation target for an option as a router `<Link>`. Keeping
   * the route wiring at the call site lets a single dropdown serve different
   * routes (profile sort, home top-clips window, ...) without duplication.
   */
  renderOptionLink: (
    option: SortDropdownOption<K>,
    active: boolean,
  ) => ReactElement
}

export function SortDropdown<K extends string>({
  label,
  value,
  options,
  contentClassName,
  renderOptionLink,
}: SortDropdownProps<K>) {
  const current = options.find((o) => o.key === value) ?? options[0]

  return (
    <div className="flex items-center gap-1.5">
      {label ? <span className={filterLabelClass}>{label}</span> : null}
      <DropdownMenu>
        <DropdownMenuTrigger
          render={
            // One sort glyph on the trigger says what the control does; the
            // menu's own icons tell the orders apart.
            <ToolbarChipTrigger
              icon={<ArrowDownUpIcon />}
              label={current?.label}
            />
          }
        />
        <DropdownMenuContent
          align="end"
          sideOffset={6}
          className={cn("w-max! min-w-48! md:min-w-40!", contentClassName)}
        >
          {options.map((opt) => (
            <DropdownMenuItem
              key={opt.key}
              className="w-full pr-8 text-left whitespace-nowrap"
              render={renderOptionLink(opt, opt.key === value)}
            >
              {opt.icon ?? defaultSortIcon(opt.key)}
              {opt.label}
              {opt.key === value ? (
                <CheckIcon className="absolute right-2.5" />
              ) : null}
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  )
}

function defaultSortIcon(key: string | undefined) {
  switch (key) {
    case "recent":
      return <Clock3Icon />
    case "oldest":
      return <HistoryIcon />
    case "top":
      return <TrophyIcon />
    case "recommended":
      return <SparklesIcon />
    case "views":
      return <EyeIcon />
    default:
      return null
  }
}
