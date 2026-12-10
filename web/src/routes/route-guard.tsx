import { useLocation, useNavigate, useRouteMatches } from "@solidjs/router"
import type { JSX } from "@solidjs/web"
import { createEffect, createMemo, Show } from "solid-js"

import { allGuards, redirectToSetup, type RouteGuard } from "@/lib/auth-guards"
import { publicConfig } from "@/lib/public-config"
import { parseSearch } from "@/lib/route-search"
import { currentSession } from "@/lib/session"

/**
 * Runs the route guards (see `@/lib/auth-guards`): `redirectToSetup`, then
 * the `info.guard` of every matched route, outermost first. While one
 * redirects, nothing below renders, so protected content never shows to
 * someone it isn't for, not even for a frame.
 *
 * Why a component and not `preload` or a redirecting `query`: the auth state
 * is already in memory when the app renders (`main.tsx` loads it first), so
 * a guard is a synchronous function of reactive values. As a memo it re-runs
 * by itself when the session ends or the config changes, which a preload
 * (run once per navigation) would not.
 */
export function RouteGuard(props: { children: JSX.Element }) {
  const matches = useRouteMatches()
  const location = useLocation()
  const navigate = useNavigate()

  const target = createMemo(() => {
    const guards: RouteGuard[] = [redirectToSetup]
    for (const match of matches()) {
      const guard = match.route.info?.guard
      if (guard) guards.push(guard)
    }
    return allGuards(...guards)({
      session: currentSession(),
      config: publicConfig(),
      pathname: location.pathname,
      query: parseSearch(location.search),
    })
  })

  createEffect(target, (next) => {
    // After the current flush: navigating inside the first render's flush
    // makes the router read the new route's lazy code before the root
    // `<Loading>` is in place, which defers the whole mount (Solid's
    // ASYNC_OUTSIDE_LOADING_BOUNDARY). Nothing below renders meanwhile.
    if (next) queueMicrotask(() => navigate(next, { replace: true }))
  })

  return <Show when={!target()}>{props.children}</Show>
}
