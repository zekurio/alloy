import { createEffect, createMemo, createSignal, type Accessor } from "solid-js"

const mediaQueryLists = new Map<string, MediaQueryList>()

function mediaQueryList(query: string): MediaQueryList {
  let mql = mediaQueryLists.get(query)
  if (!mql) {
    mql = window.matchMedia(query)
    mediaQueryLists.set(query, mql)
  }
  return mql
}

/**
 * Whether `query` matches, following viewport changes. Pass an accessor when
 * the query itself changes.
 */
export function useMediaQuery(
  query: string | Accessor<string>,
): Accessor<boolean> {
  const current = typeof query === "function" ? query : () => query
  // Bumped by the change listener; the memo re-reads `matches` on each bump.
  const [changes, setChanges] = createSignal(0)

  createEffect(current, (value) => {
    const mql = mediaQueryList(value)
    const onChange = () => setChanges((count) => count + 1)
    mql.addEventListener("change", onChange)
    return () => mql.removeEventListener("change", onChange)
  })

  // Read synchronously so the first render already reflects the viewport;
  // an effect-only update would flash the non-matching layout.
  return createMemo(() => {
    changes()
    return mediaQueryList(current()).matches
  })
}
