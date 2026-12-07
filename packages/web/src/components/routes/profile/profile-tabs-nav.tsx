import type { ProfileCounts } from "@alloy/api"
import { t } from "@alloy/i18n"
import { cn } from "@alloy/ui/lib/utils"
import { Link, useLocation } from "@tanstack/react-router"

import { formatCount } from "@/lib/number-format"
import { parseProfilePathname } from "@/lib/profile-path"

/** Where a profile view portals its type and sort controls. */
export const PROFILE_TAB_ACTIONS_ID = "profile-tab-actions"

type ProfileTabsNavProps = {
  username: string
  counts?: ProfileCounts
}

type TabSegment = "all" | "games"
type Tab = {
  segment: TabSegment
  label: string
  to: "/u/$username/all" | "/u/$username/games"
}

// Tabs switch whole views. Clips and screenshots are one view, "Posts",
// narrowed by the same All / Clips / Screenshots control as Library and the
// game pages.
const TABS: ReadonlyArray<Tab> = [
  {
    segment: "all",
    label: t("Posts"),
    to: "/u/$username/all",
  },
  {
    segment: "games",
    label: t("Games"),
    to: "/u/$username/games",
  },
]

function activeProfileSegment(pathname: string, username: string): TabSegment {
  const parsed = parseProfilePathname(pathname)
  if (!parsed || parsed.username !== username) return "all"
  return parsed.segment === "games" ? "games" : "all"
}

function tabCount(
  counts: ProfileCounts | undefined,
  segment: TabSegment,
): number | undefined {
  if (!counts) return undefined
  return segment === "games" ? counts.games : counts.clips + counts.screenshots
}

export function ProfileTabsNav({ username, counts }: ProfileTabsNavProps) {
  const { pathname } = useLocation()
  // `/u/:username` with no trailing segment defaults to feed (the index
  // route redirects there, but paint the right active state immediately).
  const active = activeProfileSegment(pathname, username)

  return (
    <div className="border-border mb-4 flex w-full items-center gap-4 border-b sm:mb-6">
      <nav
        data-slot="tabs-list"
        data-variant="profile"
        className="flex min-w-0 flex-1 gap-6 overflow-x-auto overflow-y-hidden sm:gap-8"
        aria-label={t("Profile sections")}
      >
        {TABS.map((tab) => {
          const isActive = tab.segment === active
          const count = tabCount(counts, tab.segment)
          return (
            <Link
              key={tab.segment}
              to={tab.to}
              params={{ username }}
              data-active={isActive ? "true" : undefined}
              data-empty={count === 0 && !isActive ? "true" : undefined}
              className={cn(
                // Underline tab: plain label, accent underline when active. The
                // -mb-px pulls the active border onto the nav's bottom rule.
                "group relative -mb-px inline-flex h-10 shrink-0 items-center gap-1.5 border-b-2 px-0.5",
                "border-transparent text-sm font-bold whitespace-nowrap text-foreground-muted",
                "transition-[color,border-color] duration-[var(--duration-fast)] ease-[var(--ease-out)]",
                "outline-none hover:text-foreground",
                "focus-visible:text-foreground",
                "data-active:border-accent data-active:text-foreground",
                // A section with nothing in it stays reachable but recedes.
                "data-empty:text-foreground-faint",
              )}
            >
              {tab.label}
              {count !== undefined ? (
                <span className="text-foreground-faint group-data-active:text-foreground-dim text-sm font-medium tabular-nums">
                  {formatCount(count)}
                </span>
              ) : null}
            </Link>
          )
        })}
      </nav>
      {/* The active view's own controls (type and sort) join the tab row on
          wide layouts, so filters sit one tier above the grid. */}
      <div
        id={PROFILE_TAB_ACTIONS_ID}
        className="hidden shrink-0 items-center gap-2 pb-1.5 md:flex"
      />
    </div>
  )
}
