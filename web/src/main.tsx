import { initializeClientLocale } from "@alloy/i18n"
import { render } from "@solidjs/web"

import "@/ui/styles/globals.css"
import { RouteErrorState } from "@/components/feedback/route-state"
import { removeBootSplash } from "@/lib/boot-splash"
import { installDeploymentRecovery } from "@/lib/deployment-recovery"
import { loadPublicConfig } from "@/lib/public-config"
import { resetClientState } from "@/lib/query-client"
import { loadSession } from "@/lib/session"
import {
  installSessionRecheck,
  setSessionEndedHandler,
} from "@/lib/session-recheck"
import { initTheme } from "@/ui/lib/theme"

import { Router } from "./router"
import { RootLayout } from "./routes/__root"

const root = document.getElementById("root")
if (!root) throw new Error("Missing root element")
const mount = root

installDeploymentRecovery()
initializeClientLocale()
initTheme()

// A 401 while signed in re-checks the session; once the server no longer
// knows it, the session is cleared (which sends protected pages to /login
// through the route guard) and the previous viewer's data is dropped.
installSessionRecheck()
setSessionEndedHandler(resetClientState)

async function boot() {
  try {
    // Both are needed by every route guard, so the app renders once they are
    // in; the boot splash covers the wait.
    await Promise.all([loadPublicConfig(), loadSession()])
  } catch (cause) {
    render(
      () => (
        <RouteErrorState
          error={cause}
          reset={() => window.location.reload()}
          variant="screen"
        />
      ),
      mount,
    )
    removeBootSplash()
    return
  }

  render(
    () => (
      <Router>{(props) => <RootLayout>{props.children}</RootLayout>}</Router>
    ),
    mount,
  )
}

void boot()
