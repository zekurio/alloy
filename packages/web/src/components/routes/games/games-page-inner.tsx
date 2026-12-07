import { t, tp } from "@alloy/i18n"
import { AppMainColumn, AppMainScroll } from "@alloy/ui/components/app-shell"
import { PageHeader } from "@alloy/ui/components/page-header"

import { useGamesListQuery } from "@/lib/game-queries"

import { GamesSection } from "./games-section"

export function GamesPageInner() {
  const { data: games } = useGamesListQuery()
  return (
    <AppMainColumn>
      <PageHeader
        title={t("Games")}
        description={
          games && games.length > 0
            ? tp(
                games.length,
                "{count} game with clips on this server",
                "{count} games with clips on this server",
              )
            : t("Games with clips on this server")
        }
      />
      <AppMainScroll className="!pt-5">
        <div className="flex w-full flex-col gap-6">
          <GamesSection />
        </div>
      </AppMainScroll>
    </AppMainColumn>
  )
}
