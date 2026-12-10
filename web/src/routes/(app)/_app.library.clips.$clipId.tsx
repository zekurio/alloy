import type { RouteProps } from "@solidjs/router"

import { LibraryClipEditorPage } from "@/components/routes/library/library-clip-editor-page"

/**
 * `/library/clips/:clipId`: the clip editor (guard: `requireSignedIn`). The
 * library grid's filters ride along in the search (`parseLibrarySearch`) so
 * prev/next and "back" mirror it; the editor reads them itself.
 */
export default function LibraryClipRoute(
  props: RouteProps<"/library/clips/:clipId">,
) {
  return <LibraryClipEditorPage clipId={props.params.clipId} />
}
