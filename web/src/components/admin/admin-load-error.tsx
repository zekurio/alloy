import { errorMessage } from "@/lib/error-message"
import { Callout } from "@/ui/components/callout"

/**
 * The `<Errored>` fallback of an admin list that failed to load: the error in
 * a callout where the list would be. Made outside the components so the
 * fallback isn't remade on each render.
 */
export function adminLoadError(fallbackMessage: string) {
  return (error: () => unknown) => (
    <Callout tone="destructive">
      {errorMessage(error(), fallbackMessage)}
    </Callout>
  )
}
