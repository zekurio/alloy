import {
  libraryMedia,
  librarySort,
  parseLibrarySearch,
} from "@/lib/library-search"
import { useRouteSearch } from "@/lib/route-search"
import { AppMain } from "@/ui/components/app-shell"

import { RoutePlaceholder } from "../route-placeholder"

/**
 * `/library`: the signed-in user's uploads (guard: `requireSignedIn`).
 * Legacy renders `LibraryPage sort media`.
 */
export default function LibraryIndexPage() {
  const search = useRouteSearch(parseLibrarySearch)
  return (
    <AppMain>
      <RoutePlaceholder
        route="library"
        values={[
          ["sort", librarySort(search())],
          ["media", libraryMedia(search())],
        ]}
      />
    </AppMain>
  )
}
