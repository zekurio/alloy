import { t } from "@alloy/i18n"
import type { Accessor } from "solid-js"
import { createMemo, createSignal } from "solid-js"

import { api } from "@/api/client"
import { ImageCropDialog } from "@/components/media/image-crop-dialog"
import { errorMessage } from "@/lib/error-message"
import { refreshAfterWrite } from "@/lib/refresh-after-write"
import { retryRateLimited } from "@/lib/retry-rate-limited"
import { currentUser, loadSession, setCurrentUser } from "@/lib/session"
import { userImageSrc } from "@/lib/user-display"
import { invalidateProfileIdentityCaches } from "@/lib/user-queries"

import { MediaDropdownContent, type MediaKind } from "./profile-media-controls"

// Profile settings only ever crop in "avatar" or "banner" mode.
type ProfileMediaInput = {
  image: Accessor<string>
  banner: Accessor<string>
}

type ProfileMediaChange =
  | { kind: "upload"; mode: MediaKind; blob: Blob }
  | { kind: "remove"; mode: MediaKind }

/**
 * Re-reads the session and every cached read that shows the user's name or
 * pictures (profiles, clip cards, feeds).
 */
async function refreshProfile(): Promise<void> {
  await loadSession()
  invalidateProfileIdentityCaches()
}

/** Puts a saved picture into the session user, so the app shows it at once. */
function applyToSession(mode: MediaKind, src: string | null): void {
  const user = currentUser()
  if (!user) return
  setCurrentUser(
    mode === "avatar" ? { ...user, image: src } : { ...user, banner: src },
  )
}

/**
 * Opens a dropdown at the pointer instead of under its trigger, so a menu on
 * a wide banner appears where it was clicked.
 */
function createClickAnchor() {
  const [open, setOpen] = createSignal(false)
  let isOpen = false
  let point = { x: 0, y: 0 }
  // Read on every position check, so it follows the last press.
  const anchor = {
    getBoundingClientRect: () =>
      DOMRect.fromRect({ x: point.x, y: point.y, width: 1, height: 1 }),
  }
  return {
    anchor,
    open,
    onOpenChange: (next: boolean) => {
      isOpen = next
      setOpen(next)
    },
    onTriggerPointerDown: (event: PointerEvent) => {
      if (isOpen) return
      point = { x: event.clientX, y: event.clientY }
    },
  }
}

export type ClickAnchor = ReturnType<typeof createClickAnchor>

function createProfileMediaInputs(
  onSelect: (file: File, mode: MediaKind) => void,
) {
  let avatarInput: HTMLInputElement | undefined
  let bannerInput: HTMLInputElement | undefined

  function openFilePicker(mode: MediaKind) {
    const input = mode === "avatar" ? avatarInput : bannerInput
    input?.click()
  }

  function handleFileSelect(input: HTMLInputElement, mode: MediaKind) {
    const file = input.files?.[0]
    if (!file) return
    // Reset the input so the same file can be re-selected.
    input.value = ""
    onSelect(file, mode)
  }

  // Hidden file inputs — reused for avatar and banner.
  const fileInputs = () => (
    <>
      <input
        ref={(element) => (avatarInput = element)}
        type="file"
        accept="image/jpeg,image/png,image/webp"
        class="hidden"
        onChange={(e) => handleFileSelect(e.currentTarget, "avatar")}
      />
      <input
        ref={(element) => (bannerInput = element)}
        type="file"
        accept="image/jpeg,image/png,image/webp"
        class="hidden"
        onChange={(e) => handleFileSelect(e.currentTarget, "banner")}
      />
    </>
  )

  return { fileInputs, openFilePicker }
}

function changeFailure(change: ProfileMediaChange): string {
  if (change.kind === "upload") return t("Upload failed")
  return change.mode === "avatar"
    ? t("Couldn't remove avatar")
    : t("Couldn't remove banner")
}

async function runChange(change: ProfileMediaChange): Promise<string | null> {
  if (change.kind === "upload") {
    const user =
      change.mode === "avatar"
        ? await retryRateLimited(() => api.putMyAvatar({ body: change.blob }))
        : await retryRateLimited(() => api.putMyBanner({ body: change.blob }))
    return change.mode === "avatar" ? user.image : user.banner
  }
  if (change.mode === "avatar") await api.deleteMyAvatar()
  else await api.deleteMyBanner()
  return null
}

/**
 * All profile media state and writes: avatar/banner uploads (with crop),
 * removals, the hidden file inputs, and the per-zone change/remove dropdown
 * menus.
 */
export function useProfileMedia(input: ProfileMediaInput) {
  // The shown avatar and banner: the inputs, overridden by a write's result
  // until the inputs change. The result is the only truth if the refresh
  // after a write fails, so the override survives until then.
  const [image, setImage] = createSignal(() => input.image())
  const [banner, setBanner] = createSignal(() => input.banner())
  // The mode outlives the file, so the dialog keeps its title while it
  // animates closed.
  const [cropFile, setCropFile] = createSignal<File | null>(null)
  const [cropMode, setCropMode] = createSignal<MediaKind>("avatar")
  const [uploading, setUploading] = createSignal(false)
  const [failure, setFailure] = createSignal<{
    change: ProfileMediaChange
    cause: unknown
  } | null>(null)
  const bannerAnchor = createClickAnchor()
  const avatarAnchor = createClickAnchor()
  const { fileInputs, openFilePicker } = createProfileMediaInputs(
    (file, mode) => {
      setCropMode(mode)
      setCropFile(file)
    },
  )

  /** Rejects when the write fails, after recording the failure. */
  async function change(next: ProfileMediaChange): Promise<void> {
    if (uploading()) return
    setUploading(true)
    setFailure(null)
    try {
      const src = await runChange(next)
      if (next.mode === "avatar") setImage(src ?? "")
      else setBanner(src ?? "")
      applyToSession(next.mode, src)
      // The write already saved; a failed refresh must not leave the crop
      // dialog open so Apply uploads the same image again.
      void refreshAfterWrite("profile", refreshProfile)
    } catch (cause) {
      setFailure({ change: next, cause })
      throw cause
    } finally {
      setUploading(false)
    }
  }

  const error = createMemo(() => {
    const failed = failure()
    return failed
      ? errorMessage(failed.cause, changeFailure(failed.change))
      : null
  })

  function mediaMenu(kind: MediaKind) {
    return (
      <MediaDropdownContent
        anchor={kind === "avatar" ? avatarAnchor.anchor : bannerAnchor.anchor}
        kind={kind}
        onUpload={() => openFilePicker(kind)}
        onRemove={() =>
          void change({ kind: "remove", mode: kind }).catch(() => {})
        }
      />
    )
  }

  const inputs = () => (
    <>
      {fileInputs()}
      <ImageCropDialog
        file={cropFile()}
        mode={cropMode()}
        open={cropFile() !== null}
        applying={uploading()}
        onOpenChange={(open: boolean) => {
          if (!open) setCropFile(null)
        }}
        onApply={async (result: { blob: Blob }) => {
          // Rejects on failure, so the crop dialog stays open with the error.
          await change({ kind: "upload", mode: cropMode(), blob: result.blob })
          setCropFile(null)
        }}
      />
    </>
  )

  return {
    avatarAnchor,
    bannerAnchor,
    inputs,
    error,
    hasBanner: () => !!userImageSrc(banner()),
    mediaMenu,
    openFilePicker,
    profileBanner: banner,
    profileImage: image,
    refreshProfile,
    uploading,
  }
}
