import { t } from "@alloy/i18n"
import { createMemo, type Accessor } from "solid-js"

import type { QueueClip } from "@/api/schema.gen"
import { absoluteClipHref } from "@/lib/app-paths"
import { copyTextToClipboard } from "@/lib/clipboard"

import {
  type ActiveUpload,
  canRetryActiveUpload,
  localToQueueItem,
  serverToQueueItem,
} from "./upload-queue-mapping"
import { isHandedOffToServer } from "./upload-queue-store"
import type { QueueItem } from "./upload-queue-types"

interface QueueItemHandlers {
  cancelRow: (localId: string | null, clipId: string | null) => void
  retryUpload: (localId: string) => void
  reEncodeClip: (input: { clipId: string }) => void
  onOpenClip: (row: QueueClip) => void
  dismiss: (clipId: string) => void
  releaseRetainedThumb: (clipId: string) => void
}

export function useUploadQueueItems(
  active: Accessor<ReadonlyMap<string, ActiveUpload>>,
  retainedThumbs: Accessor<ReadonlyMap<string, string>>,
  serverQueue: Accessor<QueueClip[]>,
  handlers: QueueItemHandlers,
): Accessor<QueueItem[]> {
  // Local uploads the server row has not taken over yet, and the ones it has
  // (whose local thumbnail stands in until the server's loads).
  const split = createMemo(() => {
    const rowsById = new Map(serverQueue().map((row) => [row.id, row]))
    const local: ActiveUpload[] = []
    const handedOffThumbs = new Map<string, string>()
    for (const entry of active().values()) {
      const row = entry.clipId ? rowsById.get(entry.clipId) : undefined
      if (entry.clipId && isHandedOffToServer(entry, row)) {
        if (entry.thumbUrl) handedOffThumbs.set(entry.clipId, entry.thumbUrl)
      } else {
        local.push(entry)
      }
    }
    return { local, handedOffThumbs }
  })
  const localItems = useLocalQueueItems(() => split().local, handlers)
  const serverItems = useServerQueueItems(
    serverQueue,
    () => split().local,
    () => split().handedOffThumbs,
    retainedThumbs,
    handlers,
  )
  return createMemo(() => [...localItems(), ...serverItems()])
}

function useLocalQueueItems(
  local: Accessor<ActiveUpload[]>,
  handlers: QueueItemHandlers,
) {
  return createMemo(() =>
    local().map((entry) =>
      localToQueueItem(entry, {
        onCancel: () => handlers.cancelRow(entry.localId, entry.clipId ?? null),
        onRetry: canRetryActiveUpload(entry)
          ? () => handlers.retryUpload(entry.localId)
          : undefined,
      }),
    ),
  )
}

function useServerQueueItems(
  serverQueue: Accessor<QueueClip[]>,
  local: Accessor<ActiveUpload[]>,
  handedOffThumbs: Accessor<ReadonlyMap<string, string>>,
  retainedThumbs: Accessor<ReadonlyMap<string, string>>,
  handlers: QueueItemHandlers,
) {
  return createMemo(() => {
    const localClipIds = new Set(
      local()
        .map((entry) => entry.clipId)
        .filter((clipId): clipId is string => Boolean(clipId)),
    )
    const retained = retainedThumbs()
    const handedOff = handedOffThumbs()
    return serverQueue()
      .filter((row) => !localClipIds.has(row.id))
      .map((row) =>
        serverToQueueItem(row, {
          onCancel:
            row.status === "pending" || row.status === "processing"
              ? () => handlers.cancelRow(null, row.id)
              : undefined,
          onOpen:
            row.status === "ready" || row.status === "failed"
              ? () => handlers.onOpenClip(row)
              : undefined,
          onCopyLink:
            row.status === "ready" ? () => copyClipLink(row) : undefined,
          onRetry:
            !row.encodeActive &&
            (row.status === "failed" ||
              (row.status === "ready" && row.failureReason))
              ? () => handlers.reEncodeClip({ clipId: row.id })
              : undefined,
          onDismiss:
            !row.encodeActive &&
            (row.status === "ready" || row.status === "failed")
              ? () => {
                  handlers.releaseRetainedThumb(row.id)
                  handlers.dismiss(row.id)
                }
              : undefined,
          thumbFallbackUrl: retained.get(row.id) ?? handedOff.get(row.id),
          onThumbLoad: () => handlers.releaseRetainedThumb(row.id),
        }),
      )
  })
}

async function copyClipLink(row: QueueClip): Promise<void> {
  const copied = await copyTextToClipboard(
    absoluteClipHref(row.gameSlug ?? null, row.id, window.location.origin),
    { action: "copy uploaded clip link" },
  )
  if (!copied) throw new Error(t("Couldn't copy link"))
}
