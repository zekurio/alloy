import { api } from "@/api/client"
import type { CreateClipResponse } from "@/api/schema.gen"
import { clientLogger } from "@/lib/client-log"
import { randomId } from "@/lib/random-id"

import { uploadClipSource } from "./clip-upload"
import type { PublishPayload } from "./new-clip-helpers"
import type { ActiveUpload } from "./upload-queue-mapping"

/** One run of an upload: reads its latest entry and writes changes back. */
export interface UploadAttempt {
  current: () => ActiveUpload
  update: (change: Partial<ActiveUpload>) => void
}

export async function deleteUploadClipBestEffort(
  clipId: string,
  reason: string,
): Promise<boolean> {
  try {
    await api.deleteClip({ path: { clipId } })
    return true
  } catch (cause) {
    clientLogger.warn(
      `[upload] Failed to delete clip ${clipId} after ${reason}.`,
      cause,
    )
    return false
  }
}

export async function markUploadFailedBestEffort(
  clipId: string,
): Promise<void> {
  try {
    await api.failClipUpload({ path: { clipId } })
  } catch (cause) {
    clientLogger.warn(
      `[upload] Failed to mark clip ${clipId} as failed after upload error.`,
      cause,
    )
  }
}

export async function startUpload(
  payload: PublishPayload,
  attempt: UploadAttempt,
  invalidateClips: () => void,
): Promise<{ clipId: string; completion: Promise<void> }> {
  const localClipId = attempt.current().clipId ?? randomId()
  attempt.update({ clipId: localClipId })

  const image = payload.contentType.startsWith("image/")
  const created = await api.createClip({
    body: {
      clientClipId: localClipId,
      contentType: payload.contentType,
      sizeBytes: payload.sizeBytes,
      title: payload.title,
      description: payload.description ?? undefined,
      gameId: payload.gameId,
      privacy: payload.privacy,
      mentionedUserIds:
        payload.mentionedUserIds.length > 0
          ? payload.mentionedUserIds
          : undefined,
      tags: payload.tags.length > 0 ? payload.tags : undefined,
      width: payload.width,
      height: payload.height,
      durationMs: image
        ? undefined
        : Math.max(1, Math.round(payload.durationMs)),
      trimStartMs: image ? undefined : payload.trimStartMs,
      trimEndMs: image ? undefined : payload.trimEndMs,
    },
  })
  const { clipId } = created

  attempt.update({ clipId, serverClipCreated: true })
  attempt.current().abort.signal.throwIfAborted()
  attempt.update({ status: "uploading" })
  void invalidateClips()

  return {
    clipId,
    completion: completeUpload(payload, created, attempt, invalidateClips),
  }
}

async function completeUpload(
  payload: PublishPayload,
  created: CreateClipResponse,
  attempt: UploadAttempt,
  invalidateClips: () => void,
): Promise<void> {
  const { clipId } = created
  const signal = attempt.current().abort.signal

  await uploadClipSource(
    created,
    payload.file,
    (loaded, total) => {
      attempt.update({ bytesLoaded: loaded, bytesTotal: total })
    },
    signal,
  )
  attempt.update({ status: "finalizing" })

  // Publishes the joined source: `pending` -> `processing`.
  await api.finalizeClip({ path: { clipId } })
  void invalidateClips()
}
