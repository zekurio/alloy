import type { ProfileCounts } from "@alloy/api"
import { t } from "@alloy/i18n"
import {
  SEGMENTED_TRACK_CLASS,
  segmentedItemClass,
} from "@alloy/ui/lib/segmented"
import { cn } from "@alloy/ui/lib/utils"
import { Link, useLocation } from "@tanstack/react-router"

import { formatCount } from "@/lib/number-format"
import { parseProfilePathname } from "@/lib/profile-path"

type ProfileTabsNavProps = {
  username: string
  counts?: ProfileCounts
  className?: string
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

export function ProfileTabsNav({
  username,
  counts,
  className,
}: ProfileTabsNavProps) {
  const { pathname } = useLocation()
  // `/u/:username` with no trailing segment defaults to feed (the index
  // route redirects there, but paint the right active state immediately).
  const active = activeProfileSegment(pathname, username)

  return (
    <nav
      data-slot="tabs-list"
      data-variant="profile"
      className={cn(SEGMENTED_TRACK_CLASS, className)}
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
            aria-current={isActive ? "page" : undefined}
            className={segmentedItemClass(isActive)}
          >
            {tab.label}
            {count !== undefined ? (
              <span
                className={cn(
                  "text-xs font-semibold",
                  isActive ? "text-foreground-dim" : "text-foreground-faint",
                )}
              >
                {formatCount(count)}
              </span>
            ) : null}
          </Link>
        )
      })}
    </nav>
  )
}
