/** Detach the element's source and abort any in-flight loading. */
export function teardownVideoElement(video: HTMLVideoElement): void {
  video.removeAttribute("src")
  try {
    video.load()
  } catch {
    // Some mobile browsers throw while tearing down blob-backed media.
  }
}

/** Resolves on the media event; rejects on an error, a stall or an abort. */
export function mediaEvent(
  video: HTMLVideoElement,
  type: "loadedmetadata" | "loadeddata" | "seeked",
  timeoutMs: number,
  signal: AbortSignal,
): Promise<void> {
  return new Promise((resolve, reject) => {
    const timer = window.setTimeout(
      () => finish(new Error(`Timed out waiting for ${type}`)),
      timeoutMs,
    )
    const done = () => finish(null)
    const failed = () => finish(new Error("Could not decode the video"))
    const aborted = () => finish(signal.reason)
    function finish(error: unknown) {
      window.clearTimeout(timer)
      video.removeEventListener(type, done)
      video.removeEventListener("error", failed)
      signal.removeEventListener("abort", aborted)
      if (error) reject(error)
      else resolve()
    }
    if (signal.aborted) {
      aborted()
      return
    }
    video.addEventListener(type, done, { once: true })
    video.addEventListener("error", failed, { once: true })
    signal.addEventListener("abort", aborted, { once: true })
  })
}
