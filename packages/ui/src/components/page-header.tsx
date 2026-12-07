import { cn } from "@alloy/ui/lib/utils"
import type { ComponentProps, ReactNode } from "react"

/**
 * A top-level page's title row: the page name in the display face, an
 * optional count or note after it, and room for page actions on the right.
 * Renders above the page's toolbar so every destination says where you are.
 */
function PageHeader({
  title,
  meta,
  actions,
  className,
  ...props
}: Omit<ComponentProps<"div">, "title"> & {
  title: ReactNode
  meta?: ReactNode
  actions?: ReactNode
}) {
  return (
    <div
      data-slot="page-header"
      className={cn(
        "flex min-w-0 items-end justify-between gap-4 px-[var(--app-content-padding)] pt-5 pb-1",
        className,
      )}
      {...props}
    >
      <div className="flex min-w-0 items-baseline gap-2.5">
        <h1 className="font-display text-foreground truncate text-2xl leading-8 font-bold">
          {title}
        </h1>
        {meta ? (
          <span className="text-foreground-faint shrink-0 text-sm tabular-nums">
            {meta}
          </span>
        ) : null}
      </div>
      {actions ? (
        <div className="flex shrink-0 items-center gap-2">{actions}</div>
      ) : null}
    </div>
  )
}

export { PageHeader }
