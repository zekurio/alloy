import type { MediaFilter } from "@alloy/contracts"
import { t } from "@alloy/i18n"
import { Link, useNavigate } from "@tanstack/react-router"
import { useLayoutEffect, useState } from "react"
import { createPortal } from "react-dom"

import { MediaFilterControl } from "@/components/clip/media-filter-control"
import {
  SortDropdown,
  type SortDropdownOption,
} from "@/components/clip/sort-dropdown"
import { GameFilterRail } from "@/components/routes/game-filter-rail"
import {
  profileClipSearchFor,
  type ProfileClipSort,
} from "@/lib/profile-all-search"

import { PROFILE_TAB_ACTIONS_ID } from "./profile-tabs-nav"

type GameOption = {
  slug: string
  name: string
  iconUrl: string | null
  logoUrl: string | null
}

type ClipsFilterBarProps = {
  username: string
  media: MediaFilter
  sort: ProfileClipSort
  gameSlug: string | null
  gameOptions: GameOption[]
}

const SORT_OPTIONS: ReadonlyArray<SortDropdownOption<ProfileClipSort>> = [
  { key: "recent", label: t("Newest") },
  { key: "oldest", label: t("Oldest") },
  { key: "views", label: t("Most viewed") },
]

export function ClipsFilterBar({
  username,
  media,
  sort,
  gameSlug,
  gameOptions,
}: ClipsFilterBarProps) {
  const navigate = useNavigate()
  const to = "/u/$username/all"
  // "All" is the default and stays out of the URL.
  const mediaParam = media === "all" ? undefined : media
  const [tabSlot, setTabSlot] = useState<HTMLElement | null>(null)
  useLayoutEffect(() => {
    setTabSlot(document.getElementById(PROFILE_TAB_ACTIONS_ID))
  }, [])

  const controls = (
    <>
      <MediaFilterControl
        value={media}
        onChange={(next) => {
          void navigate({
            to,
            params: { username },
            search: profileClipSearchFor(
              sort,
              gameSlug,
              next === "all" ? undefined : next,
            ),
          })
        }}
      />
      <SortDropdown
        value={sort}
        options={SORT_OPTIONS}
        renderOptionLink={(opt, active) => (
          <Link
            to={to}
            params={{ username }}
            search={profileClipSearchFor(opt.key, gameSlug, mediaParam)}
            data-active={active ? "true" : undefined}
          />
        )}
      />
    </>
  )

  return (
    <>
      {gameOptions.length > 0 ? (
        <GameFilterRail
          games={gameOptions}
          gameKey={(game) => game.slug}
          activeGame={gameSlug}
          renderLink={(game) => (
            <Link
              to={to}
              params={{ username }}
              search={profileClipSearchFor(sort, game ?? null, mediaParam)}
            />
          )}
        />
      ) : null}

      {/* Phones keep the controls beside the chips; wider layouts move
          them up into the tab row. */}
      <div className="ml-auto flex shrink-0 items-center gap-2 md:hidden">
        {controls}
      </div>
      {tabSlot ? createPortal(controls, tabSlot) : null}
    </>
  )
}
