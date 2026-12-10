import { t } from "@alloy/i18n"
import { createMemo } from "solid-js"

import {
  FilterChipRail,
  type FilterChipOption,
  type FilterChipRender,
} from "@/components/clip/filter-chip-rail"
import { GameIcon } from "@/ui/components/game-icon"

const ALL_GAMES = "__all"

type GameChip = {
  name: string
  iconUrl: string | null
  logoUrl: string | null
}

/**
 * An "All games" chip followed by one chip per game. Each chip links to the
 * page with `game` set to that game's key, or unset for "All games".
 */
export function GameFilterRail<G extends GameChip>(props: {
  games: ReadonlyArray<G>
  /** The value the page's `game` search param uses for this game. */
  gameKey: (game: G) => string
  activeGame: string | null
  /** Renders a chip as the link for `game` (see `FilterChipRender`). */
  renderLink: (game: string | undefined) => FilterChipRender
}) {
  const options = createMemo<FilterChipOption<string>[]>(() => [
    { key: ALL_GAMES, label: t("All games") },
    ...props.games.map((game) => ({
      key: props.gameKey(game),
      label: game.name,
      icon: <GameIcon src={game.iconUrl ?? game.logoUrl} name={game.name} />,
    })),
  ])

  return (
    <FilterChipRail
      options={options()}
      activeKey={props.activeGame ?? ALL_GAMES}
      renderOptionLink={(option) =>
        props.renderLink(option.key === ALL_GAMES ? undefined : option.key)
      }
    />
  )
}
