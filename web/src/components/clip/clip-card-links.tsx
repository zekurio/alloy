import { createMemo, type Accessor } from "solid-js"

import { gameHref, userProfileHref } from "@/lib/app-paths"
import type { ClipCardLabelLinkRenderer } from "@/ui/components/clip-card"

/**
 * Link renderers for a clip card's author and game labels. A plain `<a href>`
 * already navigates through the router, so these only pin the destination
 * to the card's author or game, whatever `href` the card was given.
 */
export function useClipCardAuthorLink(
  username: Accessor<string | null | undefined>,
): Accessor<ClipCardLabelLinkRenderer | undefined> {
  return createMemo(() => {
    const name = username()
    if (!name) return undefined
    const href = userProfileHref(name)

    return function renderClipCardAuthorLink(props) {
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
