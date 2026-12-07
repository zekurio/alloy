import { cn } from "@alloy/ui/lib/utils"
import type { ReactNode } from "react"

type GamesGridProps = {
  children: ReactNode
}

export function GamesGrid({ children }: GamesGridProps) {
  return (
    <div
      className={cn(
        // The clip grid's columns, so game banners and clip thumbnails line
        // up the same way on every page.
        "grid gap-x-4 gap-y-7",
        "[grid-template-columns:repeat(auto-fill,minmax(min(300px,100%),1fr))]",
      )}
    >
      {children}
    </div>
  )
}
