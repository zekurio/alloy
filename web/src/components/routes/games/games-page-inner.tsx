import { AppMainColumn, AppMainScroll } from "@/ui/components/app-shell"

import { GamesSection } from "./games-section"

export function GamesPageInner() {
  return (
    <AppMainColumn>
      <AppMainScroll>
        <div class="flex w-full flex-col gap-6">
          <GamesSection />
        </div>
      </AppMainScroll>
    </AppMainColumn>
  )
}
