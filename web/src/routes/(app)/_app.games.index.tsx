import { AppMain } from "@/ui/components/app-shell"

import { RoutePlaceholder } from "../route-placeholder"

/** `/games`: every game. Legacy renders `GamesPageInner`. */
export default function GamesPage() {
  return (
    <AppMain>
      <RoutePlaceholder route="games" />
    </AppMain>
  )
}
