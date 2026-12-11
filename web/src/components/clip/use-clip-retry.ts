import { createSignal, type Accessor } from "solid-js"

import { reEncodeClip, type ClipRow } from "@/lib/clip-queries"

import { useClipAccess } from "./use-clip-access"

/**
 * Owner/admin retry affordance for a failed clip, rendered by the player's
 * failed state. `canRetry` gates the UI; the server re-checks ownership.
 * Re-encoding a *ready* clip is a separate admin-only action (see ClipMeta).
 */
export function useClipRetry(row: Accessor<ClipRow>) {
  const access = useClipAccess(() => row().authorId)
  const [pendingId, setPendingId] = createSignal<string | null>(null)
  return {
    canRetry: access.canManage,
    retryPending: () => pendingId() !== null && pendingId() === row().id,
    onRetry: () => {
      const clipId = row().id
      setPendingId(clipId)
      // `reEncodeClip` toasts its own failure and never rejects.
      void reEncodeClip(clipId).finally(() => setPendingId(null))
    },
  }
}
