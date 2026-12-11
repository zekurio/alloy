import type { Accessor } from "solid-js"

import { useMediaQuery } from "./use-media-query"

const MOBILE_BREAKPOINT = 768

export function useIsMobile(): Accessor<boolean> {
  return useMediaQuery(`(max-width: ${MOBILE_BREAKPOINT - 1}px)`)
}
