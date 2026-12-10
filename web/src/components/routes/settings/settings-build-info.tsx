import { t } from "@alloy/i18n"
import { query } from "@solidjs/router"
import { createMemo, Errored, Loading } from "solid-js"

import { api } from "@/api/client"
import { cn } from "@/ui/lib/utils"

// The server serves the web build it was released with, so the instance's
// version is the version of the loaded web build too.
const getInstanceInfo = query(() => api.getInstance(), "instance")

/** The version of the loaded web build. */
export function SettingsBuildInfo(props: { class?: string }) {
  const instance = createMemo(() => getInstanceInfo())
  return (
    <div
      class={cn(
        "text-foreground-dim text-xs leading-relaxed break-words",
        props.class,
      )}
    >
      {/* The version line is a footnote: it never holds up or breaks the menu. */}
      <Errored fallback={null}>
        <Loading fallback={null}>
          <p>{t("Alloy Web {version}", { version: instance().version })}</p>
        </Loading>
      </Errored>
    </div>
  )
}
