import { cn } from "@alloy/ui/lib/utils"
import {
  Children,
  type ComponentProps,
  type ReactNode,
  useLayoutEffect,
  useRef,
  useState,
} from "react"

/** Masonry columns floor at this width and stretch to fill the row. */
const MASONRY_MIN_COLUMN = 260
/** Matches the `gap-2` between and within the masonry columns. */
const MASONRY_GAP = 8

export function ClipGrid({
  className,
  masonry,
  children,
  ...props
}: ComponentProps<"div"> & {
  /**
   * Each child's width / height, in order. Set, the cards stack in columns at
   * their own shapes instead of rows of 16:9.
   */
  masonry?: readonly number[]
}) {
  if (masonry)
    return (
      <MasonryGrid ratios={masonry} className={className} {...props}>
        {children}
      </MasonryGrid>
    )
  return (
    <div
      data-slot="clip-grid"
      className={cn(
        // Columns floor at 300px, four across a 1440px window, and stretch
        // with `1fr` to fill the row, so there's no dead right gutter.
        "grid grid-cols-1 gap-x-4 gap-y-7 md:[grid-template-columns:repeat(auto-fill,minmax(min(300px,100%),1fr))]",
        // content-visibility inside a scroll container has known iOS WebKit
        // scroll-geometry bugs (wrong scrollHeight, unscrollable regions), so
        // the render-skipping optimization is desktop-only.
        "md:[&>*]:[contain-intrinsic-size:260px] md:[&>*]:[content-visibility:auto]",
        className,
      )}
      {...props}
    >
      {children}
    </div>
  )
}

/**
 * Cards go, in order, into whichever column is shortest so far. CSS
 * multi-column balances a short list into a few tall columns and leaves the
 * rest of the row empty; this fills every column first.
 */
function MasonryGrid({
  ratios,
  className,
  children,
  ...props
}: ComponentProps<"div"> & { ratios: readonly number[] }) {
  const ref = useRef<HTMLDivElement>(null)
  const [count, setCount] = useState(1)

  // Measured before paint, so the first frame already has its columns.
  useLayoutEffect(() => {
    const element = ref.current
    if (!element) return
    const update = (width: number) => {
      setCount(
        Math.max(
          1,
          Math.floor(
            (width + MASONRY_GAP) / (MASONRY_MIN_COLUMN + MASONRY_GAP),
          ),
        ),
      )
    }
    update(element.getBoundingClientRect().width)
    const observer = new ResizeObserver(([entry]) => {
      if (entry) update(entry.contentRect.width)
    })
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  const items = Children.toArray(children)
  const columns: ReactNode[][] = Array.from({ length: count }, () => [])
  // Heights in column widths: every column is equally wide, so a card's
  // height is just 1 / its ratio.
  const heights = Array.from({ length: count }, () => 0)
  items.forEach((item, index) => {
    const ratio = ratios[index]
    const height = ratio && ratio > 0 ? 1 / ratio : 9 / 16
    let shortest = 0
    for (let column = 1; column < count; column += 1) {
      if (heights[column] < heights[shortest]) shortest = column
    }
    columns[shortest].push(item)
    heights[shortest] += height
  })

  return (
    <div
      ref={ref}
      data-slot="clip-grid"
      className={cn("flex items-start gap-2", className)}
      {...props}
    >
      {columns.map((column, index) => (
        <div key={index} className="flex min-w-0 flex-1 flex-col gap-2">
          {column}
        </div>
      ))}
    </div>
  )
}
