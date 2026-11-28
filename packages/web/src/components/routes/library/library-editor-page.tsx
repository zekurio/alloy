import { AppMain } from "@alloy/ui/components/app-shell"

import type { WebUploadAction } from "@/components/upload/web-upload-action"

import { UploadEditorBody } from "./library-upload-editor-body"

/** The full-screen editor for a file picked to upload. */
export function LibraryEditorPage({
  uploadAction,
}: {
  uploadAction: WebUploadAction
}) {
  const { selected, previewUrl } = uploadAction
  if (!selected || !previewUrl) return null
  return (
    <AppMain className="animate-in fade-in-0 animation-duration-[var(--duration-slow)] p-4 ease-[var(--ease-out)] motion-reduce:animate-none md:p-6">
      <UploadEditorBody
        key={`${selected.name}:${selected.sizeBytes}`}
        uploadAction={uploadAction}
        selected={selected}
        previewUrl={previewUrl}
      />
    </AppMain>
  )
}
