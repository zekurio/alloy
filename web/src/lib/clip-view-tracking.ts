import { api } from "@/api/client"

import { clientLogger } from "./client-log"

const loggedViewFailures = new Set<string>()

/** Counts a view of the clip; a failure is logged once per clip, never shown. */
export function recordClipViewBestEffort(clipId: string): void {
  api.recordClipView({ path: { clipId } }).catch((cause: unknown) => {
    if (loggedViewFailures.has(clipId)) return
    loggedViewFailures.add(clipId)
    clientLogger.warn(
      `[clips] Failed to record view for clip ${clipId}.`,
      cause,
    )
  })
}
