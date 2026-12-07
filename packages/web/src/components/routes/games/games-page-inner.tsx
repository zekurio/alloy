import { t } from "@alloy/i18n"
import { AppMainColumn, AppMainScroll } from "@alloy/ui/components/app-shell"
import { PageHeader } from "@alloy/ui/components/page-header"

import { GamesSection } from "./games-section"

export function GamesPageInner() {
  return (
    <AppMainColumn>
      <PageHeader title={t("Games")} />
      <AppMainScroll className="!pt-5">
        <div className="flex w-full flex-col gap-6">
          <GamesSection />
        </div>
      </AppMainScroll>
    </AppMainColumn>
  )
}
