import { t } from "@alloy/i18n"
import { cn } from "@alloy/ui/lib/utils"

import { version as webVersion } from "../../../../../../package.json"

/** The version of the loaded web build. */
export function SettingsBuildInfo({ className }: { className?: string }) {
  return (
    <div
      className={cn(
        "text-foreground-dim text-xs leading-relaxed break-words",
        className,
      )}
    >
      <p>{t("Alloy Web {version}", { version: webVersion })}</p>
    </div>
  )
}
