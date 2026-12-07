import { cn } from "@alloy/ui/lib/utils"
import type { ComponentProps, ReactNode } from "react"

/**
 * A top-level page's title row: the page name in the display face, an
 * optional count beside it and a one-line description under it, and room for
 * page actions on the right. Renders above the page's toolbar so every
 * destination says where you are.
 */
function PageHeader({
  title,
  meta,
  description,
  actions,
  className,
  ...props
}: Omit<ComponentProps<"div">, "title"> & {
  title: ReactNode
  /** A short count beside the title, such as "5 games". */
  meta?: ReactNode
  /** One line under the title saying what the page holds. */
  description?: ReactNode
  actions?: ReactNode
}) {
  return (
    <div
      data-slot="page-header"
      className={cn(
        "flex min-w-0 items-end justify-between gap-4 px-[var(--app-content-padding)] pt-6 pb-1",
        className,
      )}
      {...props}
    >
      <div className="flex min-w-0 flex-col gap-1">
        <div className="flex min-w-0 items-baseline gap-2.5">
          <h1 className="font-display text-foreground truncate text-[28px] leading-9">
            {title}
          </h1>
          {meta ? (
            <span className="text-foreground-faint shrink-0 text-sm tabular-nums">
              {meta}
            </span>
          ) : null}
        </div>
        {description ? (
          <p className="text-foreground-muted truncate text-[14px] leading-5">
            {description}
          </p>
        ) : null}
      </div>
      {actions ? (
        <div className="flex shrink-0 items-center gap-2">{actions}</div>
      ) : null}
    </div>
  )
}

export { PageHeader }
