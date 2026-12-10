import { AppMain } from "@/ui/components/app-shell"

import { RoutePlaceholder } from "../route-placeholder"

/**
 * `/settings` and `/settings/*`: a settings address someone arrived at
 * (guard: `requireSignedIn`). Opened from another page, settings keeps that
 * page as the real location and only shows this address (see
 * `settingsOverPage`). Here there is no page underneath, so this route shows
 * the home feed and `_app.tsx` opens the dialog on the page the path names.
 * Legacy renders `HomePageInner search={{}}`.
 */
export default function SettingsHomePage() {
  return (
    <AppMain>
      <RoutePlaceholder route="settings address (home feed underneath)" />
    </AppMain>
  )
}
