import { RouteNotFoundState } from "@/components/feedback/route-state"
import { AppMain } from "@/ui/components/app-shell"

/** Any URL no route matches, shown inside the shell. */
export default function AppNotFound() {
  return (
    <AppMain>
      <RouteNotFoundState variant="panel" />
    </AppMain>
  )
}
