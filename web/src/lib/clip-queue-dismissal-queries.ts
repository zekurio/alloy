import { api } from "@/api/client"
import { t } from "@/i18n"
import { toast } from "@/ui/lib/toast"

import { updateUploadQueue } from "./clip-queue-stream"
import { errorMessage } from "./error-message"

/**
 * Hides a clip from the upload queue. An idle clip leaves the local queue at
 * once; one still pending, processing or encoding stays until the server
 * removes it when it goes idle. Toasts a failure and resolves whether it
 * worked; never rejects.
 */
export async function dismissQueueClip(clipId: string): Promise<boolean> {
  try {
    await api.dismissClipFromQueue({ path: { clipId } })
  } catch (cause) {
    toast.error(errorMessage(cause, t("Couldn't remove from queue")))
    return false
  }
  updateUploadQueue((rows) =>
    rows.filter(
      (row) =>
        row.id !== clipId ||
        row.status === "pending" ||
        row.status === "processing" ||
        row.encodeActive,
    ),
  )
  return true
}
