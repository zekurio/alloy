import { LibraryPage } from "@/components/routes/library/library-page"
import {
  libraryMedia,
  librarySort,
  parseLibrarySearch,
} from "@/lib/library-search"
import { useRouteSearch } from "@/lib/route-search"

/** `/library`: the signed-in user's uploads (guard: `requireSignedIn`). */
export default function LibraryIndexPage() {
  const search = useRouteSearch(parseLibrarySearch)
  return (
    <LibraryPage sort={librarySort(search())} media={libraryMedia(search())} />
  )
}
