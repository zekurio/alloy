import { cn } from "@alloy/ui/lib/utils"
import type { ComponentProps, ReactNode } from "react"

/**
 * A top-level page's title row: the page name in the display face, an
 * optional count beside it, and room for page actions on the right. Renders
 * above the page's toolbar so every destination says where you are.
 */
function PageHeader({
  title,
  meta,
  actions,
  className,
  ...props
}: Omit<ComponentProps<"div">, "title"> & {
  title: ReactNode
  /** A short count beside the title, such as "5 games". */
  meta?: ReactNode
  actions?: ReactNode
}) {
  return (
    <div
      data-slot="page-header"
      className={cn(
        "flex min-w-0 items-end justify-between gap-4 px-[var(--app-content-padding)] pt-3 sm:pt-6 sm:pb-1",
        className,
      )}
      {...props}
    >
      <div className="flex min-w-0 items-baseline gap-2.5">
        <h1 className="font-display text-foreground truncate text-[22px] leading-7 sm:text-[28px] sm:leading-9">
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
