import { t } from "@alloy/i18n"
import { createSignal, type Accessor } from "solid-js"

import { apiUrl } from "@/api/client"
import {
  DEFAULT_SCREENSHOT_EDIT,
  exportScreenshot,
  type ScreenshotEdit,
} from "@/components/media/screenshot-edit"
import { ScreenshotEditor } from "@/components/media/screenshot-editor"
import { type ClipRow, updateClipImage } from "@/lib/clip-queries"
import { errorMessage } from "@/lib/error-message"

export function useLibraryScreenshotEdit(options: {
  row: Accessor<ClipRow>
  disabled: Accessor<boolean>
}) {
  const sourceVersion = () => options.row().sourceVersion
  // An edit belongs to the image it was made on; new source bytes start over.
  const [draft, setDraft] = createSignal<{
    sourceVersion: string | null
    edit: ScreenshotEdit
  }>({ sourceVersion: null, edit: DEFAULT_SCREENSHOT_EDIT })
  const edit = () => {
    const current = draft()
    return current.sourceVersion === sourceVersion()
      ? current.edit
      : DEFAULT_SCREENSHOT_EDIT
  }
  const setEdit = (next: ScreenshotEdit) =>
    setDraft({ sourceVersion: sourceVersion(), edit: next })
  const mediaUrl = () =>
    apiUrl("getClipSource", {
      path: { clipId: options.row().id },
      query: { v: sourceVersion() ?? undefined },
    })
  const [saving, setSaving] = createSignal(false)
  // The last failure, for the source version it was made on.
  const [failure, setFailure] = createSignal<{
    sourceVersion: string
    cause: unknown
  } | null>(null)
  const error = () => {
    const current = failure()
    return current && current.sourceVersion === sourceVersion()
      ? errorMessage(current.cause, t("Couldn't save changes"))
      : null
  }
  const changed = () =>
    JSON.stringify(edit()) !== JSON.stringify(DEFAULT_SCREENSHOT_EDIT)

  const save = async (): Promise<boolean> => {
    const version = sourceVersion()
    if (options.disabled() || saving() || !changed() || !version) return false
    const clipId = options.row().id
    const url = mediaUrl()
    const pending = edit()
    setSaving(true)
    setFailure(null)
    try {
      const response = await fetch(url)
      if (!response.ok) throw new Error(t("Couldn't open image"))
      const source = new File([await response.blob()], "screenshot.png", {
        type: "image/png",
      })
      const file = await exportScreenshot(source, pending)
      await updateClipImage(clipId, file, version)
      setEdit(DEFAULT_SCREENSHOT_EDIT)
      return true
    } catch (cause) {
      setFailure({ sourceVersion: version, cause })
      return false
    } finally {
      setSaving(false)
    }
  }
  return { edit, setEdit, mediaUrl, changed, saving, error, save }
}

export type LibraryScreenshotEditState = ReturnType<
  typeof useLibraryScreenshotEdit
>

/**
 * The image stage of the screenshot editor. It reads the edit once, so mount
 * it again (keyed by the source version) when the image changes.
 */
export function LibraryScreenshotEditor(props: {
  state: LibraryScreenshotEditState
  disabled: boolean
}) {
  return (
    <section class="relative flex min-w-0 flex-col gap-3 lg:min-h-0">
      <ScreenshotEditor
        mediaUrl={props.state.mediaUrl()}
        value={props.state.edit()}
        onChange={props.state.setEdit}
        disabled={props.disabled || props.state.saving()}
      />
    </section>
  )
}
