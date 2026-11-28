import { clipDownloadUrl, type ClipRow } from "@alloy/api"
import { t } from "@alloy/i18n"
import { DropdownMenuItem } from "@alloy/ui/components/dropdown-menu"
import { toast } from "@alloy/ui/lib/toast"
import { DownloadIcon } from "lucide-react"

import { startBrowserDownload } from "@/lib/browser-download"

export function clipBrowserDownloadActionSupported(row: ClipRow): boolean {
  return row.status === "ready" && Boolean(row.playbackContentType)
}

/** Downloads the clip's file through the browser, for clip action menus. */
export function ClipBrowserDownloadMenuItem({ row }: { row: ClipRow }) {
  if (!clipBrowserDownloadActionSupported(row)) return null

  return (
    <DropdownMenuItem
      onClick={(event) => {
        event.stopPropagation()
        const started = startBrowserDownload(
          clipDownloadUrl(row.id, window.location.origin),
        )
        if (!started) toast.error(t("Couldn't start download"))
      }}
    >
      <DownloadIcon />
      {t("Download")}
    </DropdownMenuItem>
  )
}
