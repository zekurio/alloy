import { t } from "@alloy/i18n"

import { cn } from "@/ui/lib/utils"

import { version as webVersion } from "../../../../../package.json"

/** The version of the loaded web build. */
export function SettingsBuildInfo(props: { class?: string }) {
  return (
    <div
      class={cn(
        "text-foreground-dim text-xs leading-relaxed break-words",
        props.class,
      )}
    >
      <p>{t("Alloy Web {version}", { version: webVersion })}</p>
    </div>
  )
}
