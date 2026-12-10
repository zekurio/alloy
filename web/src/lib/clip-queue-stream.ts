import {
  createEffect,
  createMemo,
  createRoot,
  createSignal,
  onSettled,
} from "solid-js"

import { apiUrl } from "@/api/client"
import type { Clip, QueueClip, QueueEvent } from "@/api/schema.gen"

import { clipListEdits, invalidateClipCaches } from "./clip-queries"
import { type ContractJsonValue, isObjectRecord } from "./contracts"
import { bindEventSourceListeners } from "./event-source-listeners"
import { currentUser } from "./session"
import { recheckSession } from "./session-recheck"

/**
 * The signed-in user's upload queue, kept current by the server-sent events
 * of `streamClipQueueEvents` (`GET /me/clip-queue/events`).
 *
 * A module-level store: the `EventSource` is open while at least one
 * component that called `useUploadQueueStream()` is mounted and someone is
 * signed in, and closes when the last one unmounts or the session ends. The
 * browser reconnects a dropped stream by itself; each reconnect starts with a
 * fresh `snapshot`. When the browser gives up (the server refuses the retry,
 * typically 401 after the session ended) the session is re-checked.
 *
 * Every queue change is also applied to mounted clip lists through
 * `clipListEdits`, and a finished encode refetches the clip caches.
 *
 * | Legacy                                       | New                                          |
 * | -------------------------------------------- | -------------------------------------------- |
 * | `useUploadQueueStream({ enabled })`          | `useUploadQueueStream()` (mount it where enabled) |
 * | `useUploadQueueQuery(...).data`              | `uploadQueue()`                              |
 * | `queryClient.getQueryData(clipKeys.queue())` | `uploadQueue()` / `uploadQueueLoaded()`      |
 * | `removeUploadQueueClip(rows, id)` (pure)     | `removeUploadQueueClip(id)` (updates the store) |
 * | `setQueryData(clipKeys.queue(), fn)`         | `updateUploadQueue(fn)`                      |
 */

// Null until the first snapshot of the current connection's user arrives.
const [queue, setQueue] = createSignal<QueueClip[] | null>(null, {
  ownedWrite: true,
})
const [consumers, setConsumers] = createSignal(0, { ownedWrite: true })

/**
 * The queue, newest first (the server's order). Empty before the first
 * snapshot and while signed out.
 */
export function uploadQueue(): QueueClip[] {
  return queue() ?? []
}

/** Whether the current connection has delivered its first snapshot. */
export function uploadQueueLoaded(): boolean {
  return queue() !== null
}

/** Changes the local copy of the queue (optimistic removal after a cancel). */
export function updateUploadQueue(
  update: (rows: QueueClip[]) => QueueClip[],
): void {
  setQueue((rows) => (rows ? update(rows) : rows))
}

/** Drops a clip from the local queue at once, e.g. after cancelling it. */
export function removeUploadQueueClip(clipId: string): void {
  updateUploadQueue((rows) =>
    applyQueueEvent(rows, { type: "remove", id: clipId }),
  )
}

/**
 * Keeps the queue stream open while the calling component is mounted (and
 * a user is signed in). Read the queue with `uploadQueue()`.
 */
export function useUploadQueueStream(): void {
  onSettled(() => {
    setConsumers((count) => count + 1)
    return () => setConsumers((count) => count - 1)
  })
}

function applyQueueEvent(prev: QueueClip[], event: QueueEvent): QueueClip[] {
  switch (event.type) {
    case "upsert": {
      const existing = prev.findIndex((row) => row.id === event.clip.id)
      // New row: prepend so it slots in at the top, matching the server.
      if (existing === -1) return [event.clip, ...prev]
      const next = prev.slice()
      next[existing] = event.clip
      return next
    }
    case "progress": {
      const existing = prev.findIndex((row) => row.id === event.id)
      const row = prev[existing]
      if (!row || row.encodeProgress === event.encodeProgress) return prev
      const next = prev.slice()
      next[existing] = { ...row, encodeProgress: event.encodeProgress }
      return next
    }
    case "remove": {
      const filtered = prev.filter((row) => row.id !== event.id)
      return filtered.length === prev.length ? prev : filtered
    }
  }
}

function queueClipPatch(row: QueueClip): Partial<Clip> {
  return {
    status: row.status,
    encodeActive: row.encodeActive,
    encodeProgress: row.encodeProgress,
    encodeStage: row.encodeStage,
    encodeTier: row.encodeTier,
    encodeTierIndex: row.encodeTierIndex,
    encodeTierCount: row.encodeTierCount,
    failureReason: row.failureReason,
  }
}

/** Patches lists; true when the row's encode just finished. */
function syncQueueClip(
  previous: QueueClip | undefined,
  current: QueueClip,
): boolean {
  clipListEdits.emit({ id: current.id, patch: queueClipPatch(current) })
  return Boolean(previous && previous.encodeActive && !current.encodeActive)
}

// --- payload parsing (the stream is runtime input) -------------------------

function isQueueClip(value: unknown): value is QueueClip {
  return (
    isObjectRecord(value) &&
    typeof value.id === "string" &&
    typeof value.status === "string" &&
    typeof value.encodeActive === "boolean" &&
    typeof value.encodeProgress === "number"
  )
}

function parseJson(data: string): ContractJsonValue {
  try {
    return JSON.parse(data)
  } catch {
    return null
  }
}

function parseSnapshot(data: string): QueueClip[] | null {
  const value = parseJson(data)
  if (!Array.isArray(value)) return null
  return value.filter(isQueueClip)
}

function parseEvent(data: string): QueueEvent | null {
  const value = parseJson(data)
  if (!isObjectRecord(value)) return null
  if (value.type === "upsert" && isQueueClip(value.clip)) {
    return { type: "upsert", clip: value.clip }
  }
  if (typeof value.id !== "string") return null
  if (value.type === "progress" && typeof value.encodeProgress === "number") {
    return {
      type: "progress",
      id: value.id,
      encodeProgress: value.encodeProgress,
    }
  }
  if (value.type === "remove") return { type: "remove", id: value.id }
  return null
}

// --- connection ------------------------------------------------------------

function connect(): () => void {
  const source = new EventSource(apiUrl("streamClipQueueEvents"))

  const onSnapshot = (event: MessageEvent<string>) => {
    const snapshot = parseSnapshot(event.data)
    if (!snapshot) return
    const previousById = new Map(queue()?.map((row) => [row.id, row]))
    let completed = false
    for (const row of snapshot) {
      completed = syncQueueClip(previousById.get(row.id), row) || completed
    }
    setQueue(snapshot)
    if (completed) invalidateClipCaches()
  }

  const onDelta = (message: MessageEvent<string>) => {
    const event = parseEvent(message.data)
    if (!event) return
    const rows = queue() ?? []
    const eventClipId = event.type === "upsert" ? event.clip.id : event.id
    const previous = rows.find((row) => row.id === eventClipId)
    setQueue(applyQueueEvent(rows, event))

    if (event.type === "upsert") {
      if (syncQueueClip(previous, event.clip)) invalidateClipCaches()
    } else if (event.type === "progress") {
      clipListEdits.emit({
        id: event.id,
        patch: { encodeProgress: event.encodeProgress },
      })
    } else if (previous) {
      // A dismissed clip also leaves the queue when re-encoding finishes.
      invalidateClipCaches()
    }
  }

  // `heartbeat` lands as an event nothing listens to; EventSource drops it.
  const unbind = bindEventSourceListeners(
    source,
    {
      snapshot: onSnapshot,
      upsert: onDelta,
      progress: onDelta,
      remove: onDelta,
    },
    () => {
      // CLOSED means the browser stopped reconnecting. The server ends the
      // stream once the session is gone and then refuses the retry with 401.
      if (source.readyState === EventSource.CLOSED) void recheckSession()
    },
  )

  return () => {
    unbind()
    source.close()
  }
}

createRoot(() => {
  // The user whose queue to stream, or null for no connection.
  const streamUser = createMemo(() =>
    consumers() > 0 ? (currentUser()?.id ?? null) : null,
  )
  createEffect(streamUser, (userId) => {
    if (!userId) return
    const disconnect = connect()
    return () => {
      disconnect()
      // The next connection (or user) starts from its own snapshot.
      setQueue(null)
    }
  })
})
