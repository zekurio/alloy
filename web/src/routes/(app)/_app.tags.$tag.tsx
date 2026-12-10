import type { RouteProps } from "@solidjs/router"

import { sanitizeTag } from "@/lib/contracts"
import { useRouteSearch } from "@/lib/route-search"
import { parseTagSearch, tagFilters } from "@/lib/tag-search"
import { AppMain } from "@/ui/components/app-shell"

import { RoutePlaceholder } from "../route-placeholder"

/** `/tags/:tag`: clips with a hashtag. Legacy renders `TagsPageInner tag`. */
export default function TagsPage(props: RouteProps<"/tags/:tag">) {
  const search = useRouteSearch(parseTagSearch)
  return (
    <AppMain>
      <RoutePlaceholder
        route="tag"
        values={[
          ["tag", props.params.tag],
          ["sanitized", sanitizeTag(props.params.tag)],
          ["filters", tagFilters(search())],
        ]}
      />
    </AppMain>
  )
}
