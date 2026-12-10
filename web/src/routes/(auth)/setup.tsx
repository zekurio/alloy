import { publicConfig } from "@/lib/public-config"

import { RoutePlaceholder } from "../route-placeholder"

/**
 * `/setup` (guard: `requireSetupPending`): first-run setup, outside the
 * `(auth)` frame. Legacy reads `getSetupStatus` and shows the setup-token
 * step, the OIDC admin step or the passkey admin step.
 */
export default function SetupPage() {
  return (
    <div class="bg-background text-foreground min-h-screen w-full p-6">
      <RoutePlaceholder
        route="setup"
        values={[["oidc", publicConfig().oidc]]}
      />
    </div>
  )
}
