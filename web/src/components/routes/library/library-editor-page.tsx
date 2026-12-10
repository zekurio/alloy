import { createMemo, Show } from "solid-js"

import type { SelectedFile } from "@/components/upload/new-clip-helpers"
import type { WebUploadAction } from "@/components/upload/web-upload-action"
import { AppMain } from "@/ui/components/app-shell"

import { UploadEditorBody } from "./library-upload-editor-body"

type EditorSelection = { selected: SelectedFile; previewUrl: string }

function fileKey(selection: EditorSelection | null): string | null {
  return selection
    ? `${selection.selected.name}:${selection.selected.sizeBytes}`
    : null
}

/** The full-screen editor for a file picked to upload. */
export function LibraryEditorPage(props: { uploadAction: WebUploadAction }) {
  // One editor per picked file: another pick starts a fresh editor.
  const selection = createMemo<EditorSelection | null>(
    () => {
      const selected = props.uploadAction.selected
      const previewUrl = props.uploadAction.previewUrl
      return selected && previewUrl ? { selected, previewUrl } : null
    },
    { equals: (a, b) => fileKey(a) === fileKey(b) },
  )
  return (
    <Show when={selection()} keyed>
      {(current) => (
        <AppMain class="animate-in fade-in-0 animation-duration-[var(--duration-slow)] p-4 ease-[var(--ease-out)] motion-reduce:animate-none md:p-6">
          <UploadEditorBody
            uploadAction={props.uploadAction}
            selected={current.selected}
            previewUrl={current.previewUrl}
          />
        </AppMain>
      )}
    </Show>
  )
}
