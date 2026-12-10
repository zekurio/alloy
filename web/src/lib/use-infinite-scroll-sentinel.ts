import { onSettled, type Accessor } from "solid-js"

/**
 * Returns a ref for a sentinel element near the end of a list. When the
 * sentinel scrolls into view (with a generous root margin so the next page
 * lands before the user hits the bottom) `loadMore` runs, unless a load is
 * already in flight or there are no more pages.
 *
 *   const sentinel = useInfiniteScrollSentinel(list.loadMore, list.hasMore, list.loadingMore)
 *   <div ref={sentinel} aria-hidden />
 *
 * A sentinel that mounts later (lists often render it only once a page has
 * loaded) or remounts is observed from the moment its ref runs.
 */
export function useInfiniteScrollSentinel(
  loadMore: () => unknown,
  hasMore: Accessor<boolean>,
  loadingMore: Accessor<boolean>,
): (element: Element) => void {
  let observer: IntersectionObserver | undefined
  onSettled(() => () => observer?.disconnect())

  return (element) => {
    observer?.disconnect()
    if (!globalThis.IntersectionObserver) return
    observer = new IntersectionObserver(
      (entries) => {
        if (!entries[0]?.isIntersecting) return
        if (loadingMore() || !hasMore()) return
        void loadMore()
      },
      { rootMargin: "800px" },
    )
    observer.observe(element)
  }
}
