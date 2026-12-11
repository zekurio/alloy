import type { JSX } from "@solidjs/web"

import { WebUploadActionContext } from "./upload-flow-context"
import { uploadQueueStore } from "./upload-queue-store"
import { useWebUploadAction } from "./web-upload-action"

/**
 * Holds the shell's pick-and-publish flow. The queue itself is the
 * module-level `uploadQueueStore`; `UploadFlow` attaches it to the server
 * queue while someone is signed in.
 */
export function UploadFlowProvider(props: { children: JSX.Element }) {
  const webUploadAction = useWebUploadAction(uploadQueueStore.publishClip)

  return (
    <WebUploadActionContext value={webUploadAction}>
      {props.children}
    </WebUploadActionContext>
  )
}
