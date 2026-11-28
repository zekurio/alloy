import type { ClipRow } from "@alloy/api"
import { t } from "@alloy/i18n"
import { Chip } from "@alloy/ui/components/chip"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@alloy/ui/components/dropdown-menu"
import { ChevronDownIcon, CloudIcon, Trash2Icon } from "lucide-react"

import { ClipBrowserDownloadMenuItem } from "@/components/clip/clip-download-button"
import { ClipMetadataSection } from "@/components/clip/clip-metadata-editor"
import { formatBytes } from "@/lib/storage-format"

type LocationDeleteAction = {
  disabled: boolean
  label: string
  pending: boolean
  pendingLabel: string
  onSelect: () => void
}

export function ClipFileLocation({
  row,
  deleteAction = null,
}: {
  row: ClipRow
  deleteAction?: LocationDeleteAction | null
}) {
  const sizeBytes = row.sourceSizeBytes
  const hasSize = sizeBytes !== null && sizeBytes > 0

  return (
    <ClipMetadataSection label={t("File Location")}>
      <div className="flex flex-col items-start gap-1.5">
        <DropdownMenu>
          <DropdownMenuTrigger
            render={<Chip className="max-w-full justify-start" />}
          >
            <CloudIcon />
            <span className="min-w-0 truncate">{t("On Server")}</span>
            {hasSize ? (
              <span className="text-foreground-faint font-normal">
                {"("}
                {formatBytes(sizeBytes)}
                {")"}
              </span>
            ) : null}
            <ChevronDownIcon className="text-foreground-faint" />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="start" className="min-w-56">
            <ClipBrowserDownloadMenuItem row={row} />
            {deleteAction ? (
              <>
                <DropdownMenuSeparator />
                <DropdownMenuItem
                  variant="destructive"
                  disabled={deleteAction.disabled}
                  onClick={deleteAction.onSelect}
                >
                  <Trash2Icon />
                  {deleteAction.pending
                    ? deleteAction.pendingLabel
                    : deleteAction.label}
                </DropdownMenuItem>
              </>
            ) : null}
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    </ClipMetadataSection>
  )
}
