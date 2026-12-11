import { HomePageInner } from "@/components/routes/home/home-page-inner"
import { parseHomeSearch } from "@/lib/home-search"
import { useRouteSearch } from "@/lib/route-search"

/** `/`: the home feed. */
export default function HomePage() {
  const search = useRouteSearch(parseHomeSearch)
  return <HomePageInner search={search()} />
}
