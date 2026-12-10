import type { RouteProps } from "@solidjs/router"

import { gameClipsSort, parseGameSearch } from "@/lib/game-search"
import { useRouteSearch } from "@/lib/route-search"
import { AppMain } from "@/ui/components/app-shell"

import { RoutePlaceholder } from "../route-placeholder"

/**
 * `/games/:gameId`: a game's page, and the layout of its clip permalink
 * (`props.children` is the clip modal at `/games/:gameId/clips/:clipId`, or
 * nothing). Legacy renders
 * `GameDetailPageInner gameId sort creator` followed by the outlet, and shows
 * "Game not found" / "This game doesn't exist." in an `AppMain` panel on a
 * 404 (`RouteNotFoundState variant="panel"`).
 */
export default function GameDetailPage(props: RouteProps<"/games/:gameId">) {
  const search = useRouteSearch(parseGameSearch)
  return (
    <>
      <AppMain>
        <RoutePlaceholder
          route="game"
          values={[
            ["gameId", props.params.gameId],
            ["search", search()],
            ["sort", gameClipsSort(search())],
            ["creator", search().creator ?? null],
          ]}
        />
      </AppMain>
      {props.children}
    </>
  )
}
