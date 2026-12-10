import { createSignal, onSettled, type Accessor } from "solid-js"

type ElementSize = { width: number; height: number }

/**
 * The element's rendered size, kept current by a ResizeObserver. `element`
 * returns the node a ref stored; it is read once the component has mounted.
 */
export function useElementSize(
  element: () => HTMLElement | undefined,
): Accessor<ElementSize> {
  const [size, setSize] = createSignal<ElementSize>(
    { width: 0, height: 0 },
    { equals: (a, b) => a.width === b.width && a.height === b.height },
  )

  onSettled(() => {
    const node = element()
    if (!node) return

    const readSize = () => {
      const rect = node.getBoundingClientRect()
      setSize({ width: rect.width, height: rect.height })
    }

    readSize()
    const observer = new ResizeObserver(readSize)
    observer.observe(node)
    return () => observer.disconnect()
  })

  return size
}
