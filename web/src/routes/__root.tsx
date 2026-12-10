import type { JSX } from "@solidjs/web"
import { Loading, onSettled } from "solid-js"

import { removeBootSplash } from "@/lib/boot-splash"
import { ThemeAccountSync } from "@/lib/theme-account-sync"
import { Toaster } from "@/ui/components/sonner"

import { RootOverlays } from "./layout-slots"
import { RouteBoundary } from "./route-boundary"
import { RouteGuard } from "./route-guard"

/**
 * The root layout: always mounted, around every route. It owns the app-wide
 * pieces (theme sync, root overlays, the one toast portal), the last-resort
 * error screen, the route guard, and the end of the boot splash.
 */
export function RootLayout(props: { children?: JSX.Element }) {
  return (
    <>
      <RouteBoundary variant="screen">
        {/* No fallback: until the first route is ready the boot splash is
            still up, and after that navigations keep the old page on screen
            until the next one can render. */}
        <Loading>
          <RouteGuard>
            {props.children}
            <BootSplashDone />
          </RouteGuard>
        </Loading>
      </RouteBoundary>
      <ThemeAccountSync />
      <RootOverlays />
      {/* Global toast portal, rendered once so every route can call
          `toast.*` without mounting its own. */}
      <Toaster />
    </>
  )
}

/**
 * Mounted beside the first page that passes its guards; settles once that
 * page (its lazy code, and any read it makes outside a `<Loading>` of its
 * own) has rendered.
 */
function BootSplashDone() {
  onSettled(() => removeBootSplash())
  return null
}
