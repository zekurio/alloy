import { SignUpPageInner } from "@/components/routes/sign-up/sign-up-page-inner"
import { publicConfig } from "@/lib/public-config"

/** `/sign-up` (guards: `redirectSignedIn`, `requireSignUpOpen`). */
export default function SignUpPage() {
  return <SignUpPageInner config={publicConfig()} />
}
