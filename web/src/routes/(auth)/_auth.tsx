import type { JSX } from "@solidjs/web"

import { publicConfig } from "@/lib/public-config"

import { AuthFrame } from "../layout-slots"

/** The `(auth)` layout: the sign-in pages' frame and login splash. */
export default function AuthLayout(props: { children?: JSX.Element }) {
  return (
    <AuthFrame splash={publicConfig().loginSplash}>{props.children}</AuthFrame>
  )
}
