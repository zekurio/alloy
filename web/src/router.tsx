import {
  createRouter,
  defineRoutes,
  intentPreload,
  type RouteSectionProps,
} from "@solidjs/router"
import type { JSX } from "@solidjs/web"
import { lazy } from "solid-js"

import {
  allGuards,
  browseGate,
  redirectSignedIn,
  redirectSignedInUnlessLinking,
  requirePasskeys,
  requireSetupPending,
  requireSignedIn,
  requireSignUpOpen,
} from "@/lib/auth-guards"
import { settingsHistory } from "@/lib/settings-location"

/**
 * The route table: every URL of the app, one module per route under
 * `src/routes`, each loaded on first use (`lazy`) so it is its own chunk.
 * File names follow the legacy TanStack files (`_app.games.$gameId.tsx`).
 *
 * Guards. A route that needs a signed-in user, a signed-out visitor, a
 * pending setup or the browse gate says so in `info.guard` (functions in
 * `@/lib/auth-guards`). `<RouteGuard>` in the root layout runs them, with
 * `redirectToSetup` first, before anything below renders, and re-runs them
 * whenever the session, the public config or the location changes. That is
 * the guard mechanism, chosen over the alternatives:
 * - a route `preload` runs once per navigation (and on link hover), so it
 *   would not move a page on when the session ends while it is open;
 * - a `query` that throws `redirect()` suits auth state that has to be
 *   fetched, but ours is loaded before the first render (`main.tsx`), so a
 *   guard is a synchronous function of two signals and a memo is enough.
 *
 * Data. A route that should start its reads before its code and the reads
 * of its components arrive gets a `preload` here that calls the same
 * `query` functions the screen reads (`preload: ({ params }) => void
 * getGame(params.gameId)`); link preloading on hover/focus (`intentPreload`)
 * runs it too, and the `query` cache hands the result to the screen.
 */
/**
 * A route component. Modules type their props with the pattern they are
 * mounted at (`RouteProps<"/games/:gameId">`, so `props.params.gameId` is a
 * string); declaring this as a method type keeps its parameter bivariant,
 * which lets those narrower props fit the router's general ones.
 */
type RoutePage = { render(props: RouteSectionProps): JSX.Element }["render"]

/** A lazily loaded route module (its default export is the component). */
function page(load: () => Promise<{ default: RoutePage }>) {
  return lazy(load)
}

export const routes = defineRoutes([
  {
    component: page(() => import("./routes/(app)/_app")),
    info: { guard: browseGate },
    children: [
      {
        path: "/",
        component: page(() => import("./routes/(app)/_app.index")),
      },
      {
        path: "/screenshots",
        component: page(() => import("./routes/(app)/_app.screenshots")),
      },
      {
        path: "/games",
        children: [
          {
            path: "/",
            component: page(() => import("./routes/(app)/_app.games.index")),
          },
          {
            path: "/:gameId",
            component: page(() => import("./routes/(app)/_app.games.$gameId")),
            children: [
              // The game page alone; it renders no outlet content.
              { path: "/" },
              {
                path: "/clips/:clipId",
                component: page(
                  () =>
                    import("./routes/(app)/_app.games.$gameId.clips.$clipId"),
                ),
              },
            ],
          },
        ],
      },
      {
        path: "/library",
        info: { guard: requireSignedIn },
        children: [
          {
            path: "/",
            component: page(() => import("./routes/(app)/_app.library.index")),
          },
          {
            path: "/clips/:clipId",
            component: page(
              () => import("./routes/(app)/_app.library.clips.$clipId"),
            ),
          },
        ],
      },
      {
        // `/settings` too: the splat may be empty.
        path: "/settings/*rest",
        info: { guard: requireSignedIn },
        component: page(() => import("./routes/(app)/_app.settings.$")),
      },
      {
        path: "/tags/:tag",
        component: page(() => import("./routes/(app)/_app.tags.$tag")),
      },
      {
        path: "/u/:username",
        component: page(() => import("./routes/(app)/_app.u.$username")),
        children: [
          {
            path: "/",
            component: page(
              () => import("./routes/(app)/_app.u.$username.index"),
            ),
          },
          {
            path: "/all",
            component: page(
              () => import("./routes/(app)/_app.u.$username.all"),
            ),
          },
          {
            path: "/games",
            component: page(
              () => import("./routes/(app)/_app.u.$username.games"),
            ),
          },
          {
            path: "/screenshots",
            component: page(
              () => import("./routes/(app)/_app.u.$username.screenshots"),
            ),
          },
        ],
      },
      {
        path: "*404",
        component: page(() => import("./routes/(app)/_app.not-found")),
      },
    ],
  },
  {
    component: page(() => import("./routes/(auth)/_auth")),
    children: [
      {
        path: "/login",
        info: { guard: redirectSignedInUnlessLinking },
        component: page(() => import("./routes/(auth)/_auth.login")),
      },
      {
        path: "/sign-up",
        info: { guard: allGuards(redirectSignedIn, requireSignUpOpen) },
        component: page(() => import("./routes/(auth)/_auth.sign-up")),
      },
      {
        path: "/enroll",
        component: page(() => import("./routes/(auth)/_auth.enroll")),
      },
      {
        // Legacy skips the signed-in redirect while the page shows the key a
        // recovery just made (the recovery signs the visitor in); the screen
        // brings that back when it is ported.
        path: "/recover",
        info: { guard: allGuards(redirectSignedIn, requirePasskeys("/login")) },
        component: page(() => import("./routes/(auth)/_auth.recover")),
      },
      {
        path: "/recovery-key",
        info: { guard: allGuards(requireSignedIn, requirePasskeys("/")) },
        component: page(() => import("./routes/(auth)/_auth.recovery-key")),
      },
    ],
  },
  {
    path: "/setup",
    info: { guard: requireSetupPending },
    component: page(() => import("./routes/(auth)/setup")),
  },
])

export const Router = createRouter({
  routes,
  // Browser history plus the address masking the settings overlay uses
  // (`settingsHistory`). A custom history opts out of scroll restoration by
  // default, so it is turned back on.
  history: settingsHistory(),
  scrollRestoration: true,
  // Hovering, focusing or touching a link loads the target route's code and
  // runs its preload, as the legacy `defaultPreload: "intent"` did.
  preloadLinks: intentPreload(),
})

export const { paths } = Router
