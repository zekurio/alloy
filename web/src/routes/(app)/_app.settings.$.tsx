import { HomePageInner } from "@/components/routes/home/home-page-inner"
import type { HomeSearch } from "@/lib/home-search"

const NO_FILTER: HomeSearch = {}

/**
 * `/settings` and `/settings/*`: a settings address someone arrived at
 * (guard: `requireSignedIn`). Opened from another page, settings keeps that
 * page as the real location and only shows this address (see
 * `settingsOverPage`). Here there is no page underneath, so this route shows
 * the home feed and `_app.tsx` opens the dialog on the page the path names.
 */
export default function SettingsHomePage() {
  return <HomePageInner search={NO_FILTER} />
}
