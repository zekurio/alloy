import { RouteNotFoundState } from "@/components/feedback/route-state"

/** Any URL no route matches: a full screen, without the shell. */
export default function AppNotFound() {
  return <RouteNotFoundState variant="screen" />
}
