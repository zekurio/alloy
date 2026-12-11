import type { PlayerStore } from "./video-player-store"
import type { VideoMouseEvent } from "./video-player-types"

export function useControlledVideoClick(options: {
  store: PlayerStore
  clearChromeHideTimer: () => void
  isCoarsePointer: () => boolean
  onVideoClick: () => ((event: VideoMouseEvent) => void) | undefined
  scheduleChromeHide: () => void
  setChromeVisible: (visible: boolean) => void
  togglePlay: () => void
}) {
  return (event: VideoMouseEvent) => {
    options.onVideoClick()?.(event)
    if (options.isCoarsePointer()) {
      const next = !options.store.get().chromeVisible
      options.setChromeVisible(next)
      if (next) options.scheduleChromeHide()
      else options.clearChromeHideTimer()
      return
    }
    options.setChromeVisible(true)
    options.togglePlay()
  }
}

export function useVideoChromePointerHandlers(options: {
  store: PlayerStore
  clearChromeHideTimer: () => void
  isCoarsePointer: () => boolean
  scheduleChromeHide: () => void
  setChromeVisible: (visible: boolean) => void
}) {
  const handlePointerMove = () => {
    if (options.isCoarsePointer()) return
    options.setChromeVisible(true)
    if (options.store.get().playing) options.scheduleChromeHide()
  }

  const handlePointerLeave = () => {
    if (options.isCoarsePointer()) return
    options.clearChromeHideTimer()
    options.setChromeVisible(false)
  }

  return { handlePointerMove, handlePointerLeave }
}
