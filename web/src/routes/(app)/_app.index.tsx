import { homeFeedSort, parseHomeSearch } from "@/lib/home-search"
import { useRouteSearch } from "@/lib/route-search"
import { AppMain } from "@/ui/components/app-shell"

import { RoutePlaceholder } from "../route-placeholder"

/** `/`: the home feed. Legacy renders `HomePageInner search={search}`. */
export default function HomePage() {
  const search = useRouteSearch(parseHomeSearch)
  return (
    <AppMain>
      <RoutePlaceholder
        route="home"
        values={[
          ["search", search()],
          ["sort", homeFeedSort(search())],
        ]}
      />
    </AppMain>
  )
}
