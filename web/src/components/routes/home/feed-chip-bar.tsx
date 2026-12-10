import { createDeferred } from "solid-js"

import type { FeedChipList } from "@/api/schema.gen"
import { GameFilterRail } from "@/components/routes/game-filter-rail"
import { getFeedChips, type FeedFilter } from "@/lib/feed-queries"
import type { HomeSearch } from "@/lib/home-search"

type FeedChipBarProps = {
  to?: "/" | "/screenshots"
  filter: FeedFilter
  search: HomeSearch
}

/** `to` with the home search in its query string; defaults stay out. */
export function homeSearchHref(to: string, search: HomeSearch): string {
  const params = new URLSearchParams()
  if (search.sort) params.set("sort", search.sort)
  if (search.game) params.set("game", search.game)
  const query = params.toString()
  return query ? `${to}?${query}` : to
}

const NO_CHIPS: FeedChipList = { items: [] }

export function FeedChipBar(props: FeedChipBarProps) {
  // Never suspends: until the chips load (or if they fail) the rail holds
  // only "All games", as before.
  const chips = createDeferred(
    async () => {
      try {
        return await getFeedChips(props.filter.media)
      } catch {
        return NO_CHIPS
      }
    },
    { loadingValue: NO_CHIPS },
  )

  return (
    <GameFilterRail
      games={chips().items}
      gameKey={(game) => game.id}
      activeGame={props.filter.kind === "game" ? props.filter.gameId : null}
      // Switching the game keeps the active sort.
      renderLink={(game) => (linkProps) => (
        <a
          {...linkProps}
          href={homeSearchHref(props.to ?? "/", { ...props.search, game })}
        />
      )}
    />
  )
}
