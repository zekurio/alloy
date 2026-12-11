import { createMemo, createSignal, type Accessor } from "solid-js"

type ImageLoadStatus = "idle" | "loading" | "loaded" | "error"

type ImageLoadState = {
  src: string | null | undefined
  status: ImageLoadStatus
}

const MAX_LOADED_SRCS = 256

/** Least recently loaded first, so the oldest entry is evicted. */
const loadedImageSrcs = new Set<string>()

function rememberLoaded(src: string): void {
  loadedImageSrcs.delete(src)
  loadedImageSrcs.add(src)
  if (loadedImageSrcs.size <= MAX_LOADED_SRCS) return
  const oldest = loadedImageSrcs.values().next().value
  if (oldest !== undefined) loadedImageSrcs.delete(oldest)
}

function statusForSrc(src: string | null | undefined): ImageLoadStatus {
  if (!src) return "idle"
  return loadedImageSrcs.has(src) ? "loaded" : "loading"
}

/**
 * Tracks whether the <img> rendering `src` has a decoded frame, so a
 * placeholder underneath can fade out. The state is scoped to the current
 * src, while a module-level loaded-src cache lets already-painted images
 * remount without flashing their placeholder.
 */
export function useImageLoaded(src: Accessor<string | null | undefined>) {
  const [state, setState] = createSignal<ImageLoadState>({
    src: undefined,
    status: "idle",
  })

  const status = createMemo<ImageLoadStatus>(() => {
    const current = state()
    const value = src()
    return current.src === value ? current.status : statusForSrc(value)
  })

  const setStatus = (nextStatus: ImageLoadStatus) => {
    const value = src()
    if (!value) {
      setState({ src: value, status: "idle" })
      return
    }
    if (nextStatus === "loaded") rememberLoaded(value)
    const resolved =
      nextStatus === "loading" && loadedImageSrcs.has(value)
        ? "loaded"
        : nextStatus
    setState({ src: value, status: resolved })
  }

  // A cached image can be complete before `load` would fire. The ref runs
  // while the element is being created, so look once that work is done.
  const ref = (img: HTMLImageElement) => {
    queueMicrotask(() => {
      // `src` may derive from a read that is being fetched again; the
      // image's own `load` event covers that case.
      let value: string | null | undefined
      try {
        value = src()
      } catch {
        return
      }
      if (!value || !img.complete || img.naturalWidth <= 0) return
      if (img.currentSrc && img.getAttribute("src") !== value) return
      rememberLoaded(value)
      setState({ src: value, status: "loaded" })
    })
  }

  return {
    ref,
    status,
    loaded: () => status() === "loaded",
    markLoaded: () => setStatus("loaded"),
    markError: () => setStatus("error"),
    setStatus,
  }
}
