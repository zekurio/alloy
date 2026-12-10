import { useNavigate } from "@solidjs/router"
import { createEffect } from "solid-js"

/**
 * Replaces the current entry with `href` once rendered: a route that only
 * forwards somewhere else (an old URL, an index that picks a tab).
 */
export function Navigate(props: { href: string }) {
  const navigate = useNavigate()
  createEffect(
    () => props.href,
    (href) => {
      navigate(href, { replace: true })
    },
  )
  return null
}
