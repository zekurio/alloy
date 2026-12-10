import { createEffect, createRoot, createSignal, type Accessor } from "solid-js"

import type { QueueClip } from "@/api/schema.gen"
import { invalidateClipCaches, invalidateClips } from "@/lib/clip-queries"
import {
  removeUploadQueueClip,
  uploadQueue,
  uploadQueueLoaded,
} from "@/lib/clip-queue-stream"
import { stableHue } from "@/lib/contracts"
import { randomId } from "@/lib/random-id"

import { isAbortError } from "./clip-upload"
import {
  type DeferredPublishPayload,
  isDeferredPublishPayload,
  type PublishClipInput,
  type PublishPayload,
} from "./new-clip-helpers"
import type { PublishClipFn } from "./upload-flow-context"
import {
  deleteUploadClipBestEffort,
  markUploadFailedBestEffort,
  startUpload,
  type UploadAttempt,
} from "./upload-flow-runner"
import { type ActiveUpload, canRetryActiveUpload } from "./upload-queue-mapping"
import { revokeUploadThumbUrl } from "./upload-thumbnail-urls"

/**
 * The page's own uploads, as one module-level store (legacy: a zustand store
 * per `UploadFlowProvider`). The state lives in plain variables so the
 * operations below can read what they just wrote; the signals mirror it for
 * rendering.
 */
export interface UploadQueueStore {
  /** Uploads this page still owns, by local id, until the server row takes over. */
  active: Accessor<ReadonlyMap<string, ActiveUpload>>
  /** Local thumbnails kept per clip until the server's own thumbnail loads. */
  retainedThumbs: Accessor<ReadonlyMap<string, string>>
  publishClip: PublishClipFn
  retryUpload: (localId: string) => void
  cancelRow: (localId: string | null, clipId: string | null) => void
  releaseRetainedThumb: (clipId: string) => void
  /**
   * Follows the server queue (`uploadQueue()`), handing finished local
   * uploads over to their server rows. The returned stop also drops every
   * local upload, so a signed-out or unmounted flow leaves nothing running.
   * Call it from a component body: it creates an effect.
   */
  attach: () => () => void
}

/**
 * Whether the server row has taken over from a local upload: it is
 * processing or ready and the transfer is done. Failed rows remain local
 * because the active entry owns the retry payload. Derived where the queue
 * is rendered rather than written back here, so the first frame that shows
 * the server row already hides the local one; `finishUpload` drops the
 * entry once the upload's own completion lands.
 */
export function isHandedOffToServer(
  entry: ActiveUpload,
  row: QueueClip | undefined,
): boolean {
  return (
    row !== undefined &&
    (row.status === "processing" || row.status === "ready") &&
    entry.status !== "uploading"
  )
}

export function hasUploadInFlight(
  active: ReadonlyMap<string, ActiveUpload>,
): boolean {
  for (const entry of active.values()) {
    if (entry.status !== "error") return true
  }
  return false
}

let activeState: ReadonlyMap<string, ActiveUpload> = new Map()
let retainedState: ReadonlyMap<string, string> = new Map()
const [activeSignal, setActiveSignal] = createSignal(activeState, {
  ownedWrite: true,
})
const [retainedSignal, setRetainedSignal] = createSignal(retainedState, {
  ownedWrite: true,
})

function set(next: {
  active?: ReadonlyMap<string, ActiveUpload>
  retainedThumbs?: ReadonlyMap<string, string>
}) {
  if (next.active) {
    activeState = next.active
    setActiveSignal(next.active)
  }
  if (next.retainedThumbs) {
    retainedState = next.retainedThumbs
    setRetainedSignal(next.retainedThumbs)
  }
}

const patchActive = (localId: string, change: Partial<ActiveUpload>) => {
  const current = activeState.get(localId)
  if (!current) return
  set({ active: new Map(activeState).set(localId, { ...current, ...change }) })
}

const removeActive = (localId: string) => {
  if (!activeState.has(localId)) return
  const active = new Map(activeState)
  active.delete(localId)
  set({ active })
}

// The runner writes the entry and asks for a refetch in the same tick; the
// refetch runs a tick later so the queue's own update is not held until the
// refetched lists resolve.
const invalidateClipsSoon = () => {
  window.setTimeout(invalidateClips, 0)
}

const releaseRetained = (clipId: string) => {
  const retained = retainedState.get(clipId)
  if (!retained) return
  revokeUploadThumbUrl(retained, "retained upload thumbnail URL")
  const retainedThumbs = new Map(retainedState)
  retainedThumbs.delete(clipId)
  set({ retainedThumbs })
}

// An attempt keeps the latest copy of its entry, so cleanup after a cancel
// or teardown still sees the clip id the upload reserved.
const track = (entry: ActiveUpload): UploadAttempt => {
  let latest = entry
  return {
    current: () => latest,
    update: (change) => {
      latest = { ...latest, ...change }
      patchActive(latest.localId, change)
    },
  }
}

const finishUpload = (attempt: UploadAttempt) => {
  const entry = attempt.current()
  const active = new Map(activeState)
  active.delete(entry.localId)
  if (entry.clipId && entry.thumbUrl) {
    set({
      active,
      retainedThumbs: new Map(retainedState).set(entry.clipId, entry.thumbUrl),
    })
    return
  }
  revokeUploadThumbUrl(entry.thumbUrl, "local upload thumbnail URL")
  set({ active })
}

const failUpload = (attempt: UploadAttempt, cause: unknown) => {
  const entry = attempt.current()
  if (isAbortError(cause)) {
    revokeUploadThumbUrl(entry.thumbUrl, "local upload thumbnail URL")
    removeActive(entry.localId)
    if (entry.serverClipCreated && entry.clipId) {
      void deleteUploadClipBestEffort(entry.clipId, "upload abort").then(
        (deleted) => {
          if (deleted) invalidateClips()
        },
      )
    }
    return
  }

  if (entry.serverClipCreated && entry.clipId) {
    void markUploadFailedBestEffort(entry.clipId).finally(invalidateClips)
  }
  attempt.update({
    status: "error",
    errorMessage: cause instanceof Error ? cause.message : "Upload failed",
  })
}

const beginUpload = async (attempt: UploadAttempt, payload: PublishPayload) => {
  // Keep the prepared payload so local failures can retry without reopening
  // the editor or preparing the media again.
  attempt.update({
    preparedPayload: payload,
    title: payload.title,
    hue: stableHue(payload.title),
    bytesTotal: payload.sizeBytes,
    bytesLoaded: 0,
    status: "initiating",
  })

  const { clipId, completion } = await startUpload(
    payload,
    attempt,
    invalidateClipsSoon,
  )
  void completion.then(
    () => finishUpload(attempt),
    (cause: unknown) => failUpload(attempt, cause),
  )
  return clipId
}

const prepareUpload = (
  attempt: UploadAttempt,
  prepare: DeferredPublishPayload["prepare"],
) => {
  const signal = attempt.current().abort.signal
  void prepare(signal)
    .then((payload) => {
      signal.throwIfAborted()
      return beginUpload(attempt, payload)
    })
    .catch((cause: unknown) => failUpload(attempt, cause))
}

const cancelLocalUpload = (localId: string) => {
  const entry = activeState.get(localId)
  if (!entry) return
  entry.abort.abort()
  // A running transfer rejects with the abort, and its failure path cleans up.
  if (entry.status === "uploading") return

  revokeUploadThumbUrl(entry.thumbUrl, "local upload thumbnail URL")
  removeActive(localId)
  if (entry.serverClipCreated && entry.clipId) {
    void deleteUploadClipBestEffort(entry.clipId, "local cancel").then(
      (deleted) => {
        if (deleted) invalidateClipCaches()
      },
    )
  }
}

const readyNotified = new Set<string>()
const thumbNotified = new Set<string>()

const syncServerQueue = (serverQueue: QueueClip[]) => {
  let clips = false
  let published = false
  for (const row of serverQueue) {
    if (row.hasThumb && !thumbNotified.has(row.id)) {
      thumbNotified.add(row.id)
      clips = true
    }
    if (row.status === "ready" && !readyNotified.has(row.id)) {
      readyNotified.add(row.id)
      clips = true
      published = true
    }
  }
  if (published) invalidateClipCaches()
  else if (clips) invalidateClips()
}

const dispose = () => {
  for (const entry of activeState.values()) {
    // Stop the transfer too: a detached XHR keeps sending bytes for a clip
    // no queue can show, cancel or finalize any more.
    entry.abort.abort()
    revokeUploadThumbUrl(entry.thumbUrl, "local upload thumbnail URL")
  }
  for (const url of retainedState.values()) {
    revokeUploadThumbUrl(url, "retained upload thumbnail URL")
  }
  set({ active: new Map(), retainedThumbs: new Map() })
}

function createActiveUpload(input: PublishClipInput): ActiveUpload {
  const deferred = isDeferredPublishPayload(input)
  return {
    localId: `local-${Math.random().toString(36).slice(2)}`,
    clipId: deferred ? randomId() : undefined,
    title: input.title,
    hue: stableHue(input.title),
    bytesTotal: input.sizeBytes,
    bytesLoaded: 0,
    status: deferred ? "preparing" : "initiating",
    abort: new AbortController(),
    thumbUrl: deferred ? input.thumbUrl : null,
    thumbBlurHash: deferred ? input.thumbBlurHash : null,
    prepare: deferred ? input.prepare : undefined,
  }
}

export const uploadQueueStore: UploadQueueStore = {
  active: activeSignal,
  retainedThumbs: retainedSignal,

  publishClip: async (input) => {
    const entry = createActiveUpload(input)
    set({ active: new Map(activeState).set(entry.localId, entry) })
    const attempt = track(entry)

    if (isDeferredPublishPayload(input)) {
      prepareUpload(attempt, input.prepare)
      return { clipId: entry.clipId ?? null }
    }

    try {
      return { clipId: await beginUpload(attempt, input) }
    } catch (cause) {
      failUpload(attempt, cause)
      if (isAbortError(cause)) return { clipId: null }
      throw cause
    }
  },

  retryUpload: (localId) => {
    const entry = activeState.get(localId)
    if (!entry || !canRetryActiveUpload(entry)) return
    const attempt = track(entry)
    if (!entry.preparedPayload) {
      // Preparation failed before a server clip existed, so the original
      // clip id is still unused and the prepare step can simply run again.
      if (!entry.prepare) return
      attempt.update({
        abort: new AbortController(),
        errorMessage: undefined,
        status: "preparing",
      })
      prepareUpload(attempt, entry.prepare)
      return
    }
    const payload = entry.preparedPayload
    // Creation rejects duplicate client ids, so retry with a fresh clip id
    // after dropping any server clip created by the failed attempt.
    const staleClipId = entry.serverClipCreated ? entry.clipId : undefined
    attempt.update({
      abort: new AbortController(),
      clipId: undefined,
      serverClipCreated: false,
      errorMessage: undefined,
      bytesLoaded: 0,
      status: "initiating",
    })
    if (staleClipId) {
      void deleteUploadClipBestEffort(staleClipId, "upload retry")
    }
    void beginUpload(attempt, payload).catch((cause: unknown) =>
      failUpload(attempt, cause),
    )
  },

  cancelRow: (localId, clipId) => {
    if (localId) cancelLocalUpload(localId)
    if (!clipId) return
    releaseRetained(clipId)
    removeUploadQueueClip(clipId)
    void deleteUploadClipBestEffort(clipId, "queue cancel").then((deleted) => {
      if (deleted) invalidateClipCaches()
    })
  },

  releaseRetainedThumb: releaseRetained,

  attach: () => {
    readyNotified.clear()
    thumbNotified.clear()
    return createRoot((stop) => {
      let synced: QueueClip[] | undefined
      createEffect(
        () => (uploadQueueLoaded() ? uploadQueue() : undefined),
        (serverQueue) => {
          if (!serverQueue || serverQueue === synced) return
          synced = serverQueue
          if (serverQueue.length > 0) syncServerQueue(serverQueue)
        },
      )
      return () => {
        stop()
        dispose()
      }
    })
  },
}
