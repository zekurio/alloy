import { createEffect, createMemo, onSettled, Show } from "solid-js"

import { useUploadQueueStream } from "@/lib/clip-queue-stream"
import { currentSession } from "@/lib/session"

import { useUploadQueueStore } from "./upload-flow-context"
import { hasUploadInFlight } from "./upload-queue-store"

export function UploadFlow() {
  return (
    <Show when={currentSession() !== null}>
      <AuthedUploadFlow />
    </Show>
  )
}

function AuthedUploadFlow() {
  const store = useUploadQueueStore()
  // Opens the server queue stream that feeds `uploadQueue()`.
  useUploadQueueStream()
  // Attached in the body, where the store can create its queue effect; the
  // returned stop runs on unmount.
  const detach = store.attach()
  onSettled(() => detach)

  const uploadInFlight = createMemo(() => hasUploadInFlight(store.active()))
  createEffect(uploadInFlight, (inFlight) => {
    if (!inFlight) return
    // Leaving the page drops the transfer and its prepared media, so ask
    // first while any upload still has work left on this page.
    const confirmLeave = (event: BeforeUnloadEvent) => {
      event.preventDefault()
      // WebKit and older engines only prompt when returnValue is set.
      event.returnValue = ""
    }
    window.addEventListener("beforeunload", confirmLeave)
    return () => window.removeEventListener("beforeunload", confirmLeave)
  })

  return null
}
