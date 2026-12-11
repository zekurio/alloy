import type { RouteProps } from "@solidjs/router"

import { TagsPageInner } from "@/components/routes/tags/tags-page-inner"

/** `/tags/:tag`: clips with a hashtag. */
export default function TagsPage(props: RouteProps<"/tags/:tag">) {
  return <TagsPageInner tag={props.params.tag} />
}
