import { Spinner } from "@/ui/components/spinner"
import { cn } from "@/ui/lib/utils"

/**
 * Centered spinner block for section/page loading states. Override the
 * vertical padding via `class` (e.g. "py-16") where a section needs more
 * breathing room. Use the panel variant for both lazy-panel and initial-data
 * loading so the spinner stays in the same position between them.
 *
 * The spinner waits 150 ms before fading in, so a load that finishes quickly
 * never blinks it.
 */
export function LoadingState(props: {
  variant?: "section" | "panel"
  class?: string
  spinnerClassName?: string
}) {
  const panel = () => props.variant === "panel"
  // Spinner carries the status role and "Loading" label; a second status
  // region around it would nest live regions.
  return (
    <div
      class={cn(
        "animate-delayed-appear flex items-center justify-center",
        panel() ? "text-foreground-muted h-32" : "py-12",
        props.class,
      )}
    >
      <Spinner
        class={cn(panel() ? "size-4" : "size-6", props.spinnerClassName)}
      />
    </div>
  )
}
