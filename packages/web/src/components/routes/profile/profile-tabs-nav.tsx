import type { ProfileCounts } from "@alloy/api"
import { t } from "@alloy/i18n"
import { cn } from "@alloy/ui/lib/utils"
import { Link, useLocation } from "@tanstack/react-router"

import { formatCount } from "@/lib/number-format"
import { parseProfilePathname } from "@/lib/profile-path"

type ProfileTabsNavProps = {
  username: string
  counts?: ProfileCounts
}

type TabSegment = "all" | "screenshots" | "games"
type Tab = {
  segment: TabSegment
  label: string
  to: "/u/$username/all" | "/u/$username/screenshots" | "/u/$username/games"
}

const TABS: ReadonlyArray<Tab> = [
  {
    segment: "all",
    label: t("Clips"),
    to: "/u/$username/all",
  },
  {
    segment: "screenshots",
    label: t("Screenshots"),
    to: "/u/$username/screenshots",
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
  const segment = parsed.segment
  return TABS.find((tab) => tab.segment === segment)?.segment ?? "all"
}

export function ProfileTabsNav({ username, counts }: ProfileTabsNavProps) {
  const { pathname } = useLocation()
  // `/u/:username` with no trailing segment defaults to feed (the index
  // route redirects there, but paint the right active state immediately).
  const active = activeProfileSegment(pathname, username)

  return (
    <nav
      data-slot="tabs-list"
      data-variant="profile"
      className="border-border mb-4 flex w-full gap-6 overflow-x-auto overflow-y-hidden border-b sm:mb-6 sm:gap-8"
      aria-label={t("Profile sections")}
    >
      {TABS.map((tab) => {
        const isActive = tab.segment === active
        const count = counts?.[tab.segment === "all" ? "clips" : tab.segment]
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
              <span className="text-foreground-faint group-data-active:text-foreground-dim text-xs font-semibold">
                {formatCount(count)}
              </span>
            ) : null}
          </Link>
        )
      })}
    </nav>
  )
}
