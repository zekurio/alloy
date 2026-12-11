import { createMemo, type Accessor } from "solid-js"

import { gameHref } from "@/lib/app-paths"
import type { ClipCardLabelLinkRenderer } from "@/ui/components/clip-card"

export function useClipCardGameLink(
  gameId: Accessor<number | string | null | undefined>,
): Accessor<ClipCardLabelLinkRenderer | undefined> {
  return createMemo(() => {
    const id = gameId()
    if (!id) return undefined
    const href = gameHref(String(id))

    return function renderClipCardGameLink(props) {
      return (
        <a
          href={href}
          class={props.class}
          onClick={(event) => props.onClick(event)}
          aria-label={props.ariaLabel}
        >
          {props.children}
        </a>
      )
    } satisfies ClipCardLabelLinkRenderer
  })
}
