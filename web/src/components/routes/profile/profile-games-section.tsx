import { t } from "@alloy/i18n"
import { Errored, For, Loading, Show } from "solid-js"

import { ContentEmptyState } from "@/components/feedback/empty-state"
import { GameCard } from "@/components/game/game-card"
import { GamesGrid } from "@/components/routes/games/games-grid"
import { LoadErrorState } from "@/components/routes/load-error"
import { createProfileGamesList } from "@/lib/user-queries"
import { Button } from "@/ui/components/button"
import { LoadingState } from "@/ui/components/loading-state"

function ProfileGamesBody(props: { username: string }) {
  const list = createProfileGamesList(() => props.username)
  return (
    <Show
      when={list.items().length > 0}
      fallback={
        <ContentEmptyState
          seed={`profile-games-${props.username}`}
          title={t("No games yet")}
        />
      }
    >
      <section>
        <GamesGrid>
          <For each={list.items()} keyed={(game) => game.id}>
            {(game) => (
              <GameCard
                game={game()}
                link={{
                  kind: "user-clips",
                  username: props.username,
                  slug: game().slug,
                }}
              />
            )}
          </For>
        </GamesGrid>
        <Show when={list.hasMore()}>
          <Button
            class="mt-6"
            variant="secondary"
            disabled={list.loadingMore()}
            onClick={() => void list.loadMore()}
          >
            {t("Load more")}
          </Button>
        </Show>
      </section>
    </Show>
  )
}

function gamesFailure(_error: () => unknown, reset: () => void) {
  return <LoadErrorState title={t("Couldn't load games")} onRetry={reset} />
}

export function ProfileGamesSection(props: { username: string }) {
  return (
    <Errored fallback={gamesFailure}>
      <Loading
        fallback={
          <section>
            <LoadingState />
          </section>
        }
      >
        <ProfileGamesBody username={props.username} />
      </Loading>
    </Errored>
  )
}
