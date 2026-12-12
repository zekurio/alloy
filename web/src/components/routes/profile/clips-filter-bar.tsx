import { useNavigate } from "@solidjs/router"
import { Show } from "solid-js"

import { MediaFilterControl } from "@/components/clip/media-filter-control"
import {
  SortDropdown,
  type SortDropdownOption,
} from "@/components/clip/sort-dropdown"
import { GameFilterRail } from "@/components/routes/game-filter-rail"
import { t } from "@/i18n"
import { userProfileHref } from "@/lib/app-paths"
import type { MediaFilter } from "@/lib/contracts"
import {
  profileClipSearchFor,
  type ProfileClipSearch,
  type ProfileClipSort,
} from "@/lib/profile-all-search"

export type GameOption = {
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

/** The Posts tab's URL with `search` as its query string. */
function profileAllHref(username: string, search: ProfileClipSearch): string {
  const params = new URLSearchParams()
  if (search.media) params.set("media", search.media)
  if (search.sort) params.set("sort", search.sort)
  if (search.game) params.set("game", search.game)
  const query = params.toString()
  const path = `${userProfileHref(username)}/all`
  return query ? `${path}?${query}` : path
}

export function ClipsFilterBar(props: ClipsFilterBarProps) {
  const navigate = useNavigate()
  // "All" is the default and stays out of the URL.
  const mediaParam = () => (props.media === "all" ? undefined : props.media)

  return (
    <>
      <Show when={props.gameOptions.length > 0 || props.gameSlug !== null}>
        <GameFilterRail
          games={props.gameOptions}
          gameKey={(game) => game.slug}
          activeGame={props.gameSlug}
          renderLink={(game) => (linkProps) => (
            <a
              {...linkProps}
              href={profileAllHref(
                props.username,
                profileClipSearchFor(props.sort, game ?? null, mediaParam()),
              )}
            />
          )}
        />
      </Show>

      <div class="ml-auto flex shrink-0 items-center gap-2">
        <MediaFilterControl
          value={props.media}
          onChange={(next) => {
            navigate(
              profileAllHref(
                props.username,
                profileClipSearchFor(
                  props.sort,
                  props.gameSlug,
                  next === "all" ? undefined : next,
                ),
              ),
            )
          }}
        />
        <SortDropdown
          value={props.sort}
          options={SORT_OPTIONS}
          renderOptionLink={(opt, active) => (linkProps) => (
            <a
              {...linkProps}
              href={profileAllHref(
                props.username,
                profileClipSearchFor(opt.key, props.gameSlug, mediaParam()),
              )}
              data-active={active ? "true" : undefined}
            />
          )}
        />
      </div>
    </>
  )
}
