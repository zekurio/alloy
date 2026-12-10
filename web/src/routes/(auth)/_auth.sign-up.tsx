import { publicConfig } from "@/lib/public-config"

import { RoutePlaceholder } from "../route-placeholder"

/**
 * `/sign-up` (guards: `redirectSignedIn`, `requireSignUpOpen`). Legacy
 * renders `SignUpPageInner config`.
 */
export default function SignUpPage() {
  return (
    <RoutePlaceholder
      route="sign-up"
      values={[
        ["openRegistrations", publicConfig().openRegistrations],
        ["oidc", publicConfig().oidc],
      ]}
    />
  )
}
