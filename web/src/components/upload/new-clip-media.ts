import { t } from "@alloy/i18n"
import { query } from "@solidjs/router"

import { api } from "@/api/client"
import type { UploadLimits } from "@/api/schema.gen"
import { requireObjectUrl, revokeObjectUrl } from "@/lib/object-url"
import { formatBytes } from "@/lib/storage-format"
import { teardownVideoElement } from "@/lib/video-events"

import type { SelectedFile } from "./new-clip-helpers"

const VIDEO_LOAD_TIMEOUT_MS = 15000

type VideoSession = {
  video: HTMLVideoElement
  cleanup: () => void
}

export type ProbedFile = Omit<SelectedFile, "contentType">

// The public instance info carries the effective upload limits. Same key as
// the settings screens use, so an admin's limit change revalidates it here.
const getInstanceInfo = query(() => api.getInstance(), "instance")

/** The instance's effective upload limits (legacy `serverInfo.uploadLimits`). */
export async function fetchUploadLimits(): Promise<UploadLimits> {
  return (await getInstanceInfo()).uploadLimits
}

export function probeFile(file: File): Promise<ProbedFile> {
  if (file.type.startsWith("image/") || /\.(png|jpe?g|webp)$/i.test(file.name))
    return probeImage(file)
  return new Promise<ProbedFile>((resolve, reject) => {
    const { video, cleanup: cleanupVideo } = createVideoSession(
      file,
      "metadata",
    )
    let settled = false
    let timeoutId = 0
    const cleanup = () => {
      window.clearTimeout(timeoutId)
      cleanupVideo()
    }

    const fail = (message: string) => {
      if (settled) return
      settled = true
      cleanup()
      reject(new Error(message))
    }

    video.onloadedmetadata = () => {
      if (settled) return
      settled = true
      const width = video.videoWidth
      const height = video.videoHeight
      const durationMs = Math.round((video.duration || 0) * 1000)
      cleanup()
      if (!width || !height || !durationMs) {
        reject(new Error(t("Could not read video metadata")))
        return
      }
      resolve({
        file,
        name: file.name,
        durationMs,
        width,
        height,
        sizeBytes: file.size,
      })
    }
    video.onerror = () => {
      fail(videoErrorMessage(video, t("Could not read video metadata")))
    }
    timeoutId = window.setTimeout(() => {
      fail(t("Timed out while reading video metadata"))
    }, VIDEO_LOAD_TIMEOUT_MS)
    video.load()
  })
}

async function probeImage(file: File): Promise<ProbedFile> {
  const limits = await fetchUploadLimits()
  if (file.size > limits.screenshotMaxBytes)
    throw new Error(
      t("Screenshot exceeds {limit}", {
        limit: formatBytes(limits.screenshotMaxBytes),
      }),
    )
  const image = await createImageBitmap(file)
  try {
    const { width, height } = image
    if (width * height > limits.screenshotMaxPixels)
      throw new Error(t("Image dimensions are too large"))
    return {
      file,
      name: file.name,
      durationMs: 0,
      width,
      height,
      sizeBytes: file.size,
    }
  } finally {
    image.close()
  }
}

function createVideoSession(
  file: File,
  preload: HTMLVideoElement["preload"],
): VideoSession {
  const url = requireObjectUrl(file, "video file URL")
  const video = document.createElement("video")
  video.preload = preload
  video.muted = true
  video.playsInline = true
  video.src = url

  return {
    video,
    cleanup: () => {
      revokeObjectUrl(url, "video file URL")
      teardownVideoElement(video)
    },
  }
}

function videoErrorMessage(video: HTMLVideoElement, fallback: string): string {
  const message = video.error?.message
  return message ? t("{fallback}: {message}", { fallback, message }) : fallback
}
