import type { RouteProps } from "@solidjs/router"

import { parseLibrarySearch } from "@/lib/library-search"
import { useRouteSearch } from "@/lib/route-search"
import { AppMain } from "@/ui/components/app-shell"

import { RoutePlaceholder } from "../route-placeholder"

/**
 * `/library/clips/:clipId`: the clip editor (guard: `requireSignedIn`). The
 * library grid's filters ride along in the search so prev/next and "back"
 * mirror it. Legacy renders `LibraryClipEditorPage clipId`.
 */
export default function LibraryClipRoute(
  props: RouteProps<"/library/clips/:clipId">,
) {
  const search = useRouteSearch(parseLibrarySearch)
  return (
    <AppMain>
      <RoutePlaceholder
        route="library clip editor"
        values={[
          ["clipId", props.params.clipId],
          ["search", search()],
        ]}
      />
    </AppMain>
  )
}
