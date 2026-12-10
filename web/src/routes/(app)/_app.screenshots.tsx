import { parseHomeSearch } from "@/lib/home-search"
import { useRouteSearch } from "@/lib/route-search"
import { AppMain } from "@/ui/components/app-shell"

import { RoutePlaceholder } from "../route-placeholder"

/**
 * `/screenshots`: the home feed, screenshots only. Legacy renders
 * `HomePageInner screenshots search={search}`.
 */
export default function ScreenshotsPage() {
  const search = useRouteSearch(parseHomeSearch)
  return (
    <AppMain>
      <RoutePlaceholder route="screenshots" values={[["search", search()]]} />
    </AppMain>
  )
}
