import { AppMainColumn, AppMainScroll } from "@alloy/ui/components/app-shell"

import { GamesSection } from "./games-section"

export function GamesPageInner() {
  return (
    <AppMainColumn>
      <AppMainScroll>
        <div className="flex w-full flex-col gap-6">
          <GamesSection />
        </div>
      </AppMainScroll>
    </AppMainColumn>
  )
}
