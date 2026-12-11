import { HomePageInner } from "@/components/routes/home/home-page-inner"
import { parseHomeSearch } from "@/lib/home-search"
import { useRouteSearch } from "@/lib/route-search"

/** `/screenshots`: the home feed, screenshots only. */
export default function ScreenshotsPage() {
  const search = useRouteSearch(parseHomeSearch)
  return <HomePageInner screenshots search={search()} />
}
