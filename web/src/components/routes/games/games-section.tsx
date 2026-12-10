import { t } from "@alloy/i18n"
import { createMemo, Errored, For, Loading, Show } from "solid-js"

import { ContentEmptyState } from "@/components/feedback/empty-state"
import { GameCard } from "@/components/game/game-card"
import { LoadErrorState } from "@/components/routes/load-error"
import { getGamesList } from "@/lib/game-queries"
import { LoadingState } from "@/ui/components/loading-state"

import { GamesGrid } from "./games-grid"

function GamesEmpty() {
  return (
    <ContentEmptyState
      seed="games-empty"
      size="lg"
      title={t("No games yet")}
      hint={t("Upload a clip and pick a game to seed this list.")}
    />
  )
}

function GamesList() {
  const games = createMemo(() => getGamesList())
  return (
    <Show when={games().length > 0} fallback={<GamesEmpty />}>
      <GamesGrid>
        <For each={games()} keyed={(game) => game.id}>
          {(game) => (
            <GameCard
              game={game()}
              link={{ kind: "game", slug: game().slug }}
            />
          )}
        </For>
      </GamesGrid>
    </Show>
  )
}

/** The `<Errored>` fallback; kept outside the component so it isn't remade. */
function gamesLoadError(_error: () => unknown, reset: () => void) {
  return (
    <LoadErrorState title={t("Couldn't load games")} onRetry={() => reset()} />
  )
}

export function GamesSection() {
  return (
    <section>
      <Errored fallback={gamesLoadError}>
        <Loading fallback={<LoadingState />}>
          <GamesList />
        </Loading>
      </Errored>
    </section>
  )
}
