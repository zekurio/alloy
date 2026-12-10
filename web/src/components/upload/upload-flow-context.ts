import { createContext, useContext } from "solid-js"

import type { QueueClip } from "@/api/schema.gen"
import { useOpenClipDialog } from "@/lib/clip-navigation"
import { reEncodeClip } from "@/lib/clip-queries"
import { dismissQueueClip } from "@/lib/clip-queue-dismissal-queries"
import { uploadQueue } from "@/lib/clip-queue-stream"

import type { PublishClipInput } from "./new-clip-helpers"
import { useUploadQueueItems } from "./upload-flow-queue-items"
import { type UploadQueueStore, uploadQueueStore } from "./upload-queue-store"
import type { QueueItem } from "./upload-queue-types"
import type { WebUploadAction } from "./web-upload-action"

export interface PublishClipResult {
  /** Server clip id once the upload is queued, or null when cancelled. */
  clipId: string | null
}

export type PublishClipFn = (
  payload: PublishClipInput,
) => Promise<PublishClipResult>

export interface UploadQueueState {
  /** Reactive: read it where it is used, not destructured up front. */
  readonly queue: QueueItem[]
}

export interface UploadFlowActions {
  publishClip: PublishClipFn
}

/** Provided by `UploadFlowProvider`; one pick-and-publish flow per app shell. */
export const WebUploadActionContext = createContext<WebUploadAction>()

/** The page's upload store. Module-level now, so this only hands it out. */
export function useUploadQueueStore(): UploadQueueStore {
  return uploadQueueStore
}

/**
 * The app-wide queue: this page's local uploads and the server's queue (kept
 * current by the stream `UploadFlow` opens). `queue` is a reactive getter.
 */
export function useUploadQueue(): UploadQueueState {
  const store = useUploadQueueStore()
  const openClipDialog = useOpenClipDialog()
  const queue = useUploadQueueItems(
    store.active,
    store.retainedThumbs,
    uploadQueue,
    {
      cancelRow: store.cancelRow,
      retryUpload: store.retryUpload,
      reEncodeClip: ({ clipId }) => void reEncodeClip(clipId),
      onOpenClip: (row: QueueClip) => openClipDialog(row.id, row.gameSlug),
      dismiss: (clipId) => void dismissQueueClip(clipId),
      releaseRetainedThumb: store.releaseRetainedThumb,
    },
  )
  return {
    get queue() {
      return queue()
    },
  }
}

export function useUploadActions(): UploadFlowActions {
  return { publishClip: useUploadQueueStore().publishClip }
}

export function useWebUploadActionContext(): WebUploadAction {
  return useContext(WebUploadActionContext)
}
