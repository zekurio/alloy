import { t } from "@alloy/i18n"
import { createMemo, type Accessor } from "solid-js"

import { useUploadQueue } from "./upload-flow-context"
import { isCompletedQueueStatus, type QueueItem } from "./upload-queue-types"

export interface UploadQueueSummary {
  /** All visible queue rows, including completed and failed work. */
  items: QueueItem[]
  activeCount: number
  failedCount: number
  label: string
  /**
   * Mean progress (0-100) of the active jobs that report a number, or null
   * when none do yet.
   */
  progress: number | null
}

/**
 * Collapses the app-wide upload/download queue into the compact shape the
 * upload center needs. Null only when the queue has no visible rows.
 */
export function useUploadQueueSummary(): Accessor<UploadQueueSummary | null> {
  const uploadQueue = useUploadQueue()
  return createMemo(() => {
    const queue = uploadQueue.queue
    if (queue.length === 0) return null

    const active = queue.filter(
      (item) =>
        item.status !== "failed" && !isCompletedQueueStatus(item.status),
    )
    const failedCount = queue.filter((item) => item.status === "failed").length
    const measured = active.filter(
      (item) => item.showProgress !== false && !item.indeterminate,
    )

    return {
      items: queue,
      activeCount: active.length,
      failedCount,
      label: summaryLabel(active, failedCount),
      progress:
        measured.length > 0
          ? measured.reduce((sum, item) => sum + item.progress, 0) /
            measured.length
          : null,
    }
  })
}

function summaryLabel(active: QueueItem[], failedCount: number): string {
  if (active.length === 0 && failedCount > 0) {
    return t("{count} failed", { count: failedCount })
  }
  if (active.length === 0) return t("No active jobs")
  if (active.some((item) => item.phase === "upload")) return t("Uploading…")
  if (active.some((item) => item.phase === "processing")) {
    return t("Processing…")
  }
  return t("Uploading…")
}
