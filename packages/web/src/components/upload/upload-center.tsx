import { t, tp } from "@alloy/i18n"
import { NumberBadge } from "@alloy/ui/components/badge"
import { Button } from "@alloy/ui/components/button"
import {
  Popover,
  PopoverContent,
  PopoverHeader,
  PopoverTitle,
  PopoverTrigger,
} from "@alloy/ui/components/popover"
import { cssVariables } from "@alloy/ui/lib/css-properties"
import { cn } from "@alloy/ui/lib/utils"
import { Link } from "@tanstack/react-router"
import {
  ArrowRightIcon,
  InboxIcon,
  TriangleAlertIcon,
  UploadCloudIcon,
} from "lucide-react"
import { useState } from "react"

import { GlobalUploadControl } from "./global-upload-control"
import { QueueItemRow } from "./queue-progress"
import { useUploadQueueSummary } from "./use-upload-queue-summary"

/**
 * The desktop upload activity center, an icon button in the header beside
 * the Upload button. Its popover keeps transfer and server-side processing
 * progress together.
 */
export function UploadCenter() {
  const [open, setOpen] = useState(false)
  const summary = useUploadQueueSummary()
  const activeCount = summary?.activeCount ?? 0
  const itemCount = summary?.items.length ?? 0
  const failedOnly =
    summary !== null && summary.activeCount === 0 && summary.failedCount > 0

  // An empty queue has nothing to show, so the header keeps just the upload
  // button until the first file is queued.
  if (itemCount === 0 && !open) return null

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        render={
          <button
            type="button"
            aria-label={
              summary
                ? t("Upload center: {label}", { label: summary.label })
                : t("Upload center")
            }
            title={t("Upload center")}
            className={cn(
              "relative flex size-9 appearance-none items-center justify-center rounded-lg outline-none",
              "text-foreground-dim transition-colors duration-[var(--duration-fast)] ease-[var(--ease-out)]",
              "hover:bg-surface-raised hover:text-foreground data-[popup-open]:bg-surface-raised data-[popup-open]:text-foreground",
              "focus-visible:ring-ring focus-visible:ring-offset-background focus-visible:ring-2 focus-visible:ring-offset-2",
            )}
          />
        }
      >
        {failedOnly ? (
          <TriangleAlertIcon className="text-warning size-5" />
        ) : summary?.activeCount ? (
          <UploadCloudIcon className="text-accent size-5" />
        ) : (
          <InboxIcon className="size-5" />
        )}
        {activeCount > 0 ? (
          <NumberBadge aria-hidden className="absolute -top-0.5 -right-0.5">
            {activeCount > 99 ? "99+" : activeCount}
          </NumberBadge>
        ) : null}
      </PopoverTrigger>
      <PopoverContent
        align="end"
        side="bottom"
        sideOffset={10}
        className="max-h-[calc(100dvh-var(--header-h)-var(--app-content-padding)-var(--app-content-padding))] w-[420px] max-w-[calc(100vw-var(--sidebar-rail)-var(--app-content-padding)-var(--app-content-padding))] gap-0 overflow-hidden border p-0 ring-0"
        style={cssVariables({
          transformOrigin: "top right",
        })}
      >
        <PopoverHeader>
          <PopoverTitle className="text-sm font-semibold">
            {t("Uploads")}
          </PopoverTitle>
          <div className="text-foreground-muted text-xs font-semibold tabular-nums">
            {itemCount === 0
              ? t("empty")
              : tp(itemCount, "{count} item", "{count} items")}
          </div>
        </PopoverHeader>
        <div className="max-h-[28rem] min-h-0 flex-1 overflow-y-auto px-2 py-2">
          {summary ? (
            <div className="flex flex-col">
              {summary.items.map((item) => (
                <QueueItemRow key={item.id} item={item} />
              ))}
            </div>
          ) : (
            <div className="flex flex-col items-center justify-center gap-1 px-6 py-8 text-center">
              <p className="text-foreground text-sm font-medium">
                {t("Nothing in the queue")}
              </p>
              <p className="text-foreground-muted text-xs font-semibold">
                {t("New uploads and processing jobs appear here.")}
              </p>
            </div>
          )}
        </div>
        <div className="border-border grid shrink-0 grid-cols-2 items-center gap-2 border-t p-2">
          <Button
            nativeButton={false}
            variant="ghost"
            size="sm"
            className="text-foreground-muted w-full justify-between"
            render={
              <Link to="/library" onClick={() => setOpen(false)}>
                <span>{t("Open library")}</span>
                <ArrowRightIcon className="text-foreground-dim size-4" />
              </Link>
            }
          />
          <div className="[&>button]:w-full">
            <GlobalUploadControl variant="center" />
          </div>
        </div>
      </PopoverContent>
    </Popover>
  )
}
