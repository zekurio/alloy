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
import { Spinner } from "@alloy/ui/components/spinner"
import { cssVariables } from "@alloy/ui/lib/css-properties"
import { cn } from "@alloy/ui/lib/utils"
import { Link } from "@tanstack/react-router"
import { ArrowRightIcon, CheckIcon, TriangleAlertIcon } from "lucide-react"
import { useState } from "react"

import { GlobalUploadControl } from "./global-upload-control"
import { QueueItemRow, QueueProgressBar } from "./queue-progress"
import { useUploadQueueSummary } from "./use-upload-queue-summary"

/**
 * The header's one upload control. Idle, it is the Upload button. While
 * anything transfers, processes or has failed, it turns into a status pill
 * with a progress line, and opens the queue, which has its own Upload
 * button.
 */
export function UploadCenter() {
  const [open, setOpen] = useState(false)
  const summary = useUploadQueueSummary()
  const activeCount = summary?.activeCount ?? 0
  const failedCount = summary?.failedCount ?? 0
  const itemCount = summary?.items.length ?? 0
  const progress = summary?.progress ?? null

  // Finished clips are in the Library, so only live or failed work takes
  // the button over.
  if (activeCount === 0 && failedCount === 0 && !open) {
    return <GlobalUploadControl variant="header" />
  }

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
              "relative inline-flex h-9 shrink-0 appearance-none items-center gap-2 overflow-hidden rounded-lg border px-3.5 text-sm font-semibold outline-none",
              "border-border-strong text-foreground transition-colors duration-[var(--duration-fast)] ease-[var(--ease-out)]",
              "hover:bg-surface-raised data-[popup-open]:bg-surface-raised",
              "focus-visible:ring-ring focus-visible:ring-offset-background focus-visible:ring-2 focus-visible:ring-offset-2",
            )}
          />
        }
      >
        {activeCount > 0 ? (
          <Spinner className="text-accent size-4" />
        ) : failedCount > 0 ? (
          <TriangleAlertIcon className="text-warning size-4" />
        ) : (
          <CheckIcon className="text-success size-4" />
        )}
        <span>
          {activeCount > 0 || failedCount > 0 ? summary?.label : t("Uploads")}
        </span>
        {activeCount > 0 && progress !== null ? (
          <span className="text-foreground-dim tabular-nums">
            {Math.round(progress)}%
          </span>
        ) : null}
        {activeCount > 1 ? (
          <NumberBadge aria-hidden>
            {activeCount > 99 ? "99+" : activeCount}
          </NumberBadge>
        ) : null}
        {activeCount > 0 ? (
          // The pill's bottom edge doubles as the overall progress.
          <QueueProgressBar
            value={progress ?? 0}
            indeterminate={progress === null}
            className="pointer-events-none absolute inset-x-0 bottom-0 [&>div]:h-0.5 [&>div]:rounded-none [&>div]:bg-transparent"
          />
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
