import { t } from "@alloy/i18n"
import { query, useLocation, useNavigate } from "@solidjs/router"
import { redirect } from "@solidjs/web"

import { isApiError } from "@/api/client"
import type { Clip } from "@/api/schema.gen"
import { toast } from "@/ui/lib/toast"

import { clipHref, gameHref } from "./app-paths"
import { getClip } from "./clip-queries"
import { clipKeys } from "./clip-query-keys"
import type { SettingsHistoryState } from "./settings-location"

/**
 * | Legacy                                           | New                                          |
 * | ------------------------------------------------ | -------------------------------------------- |
 * | `clipPermalink(clipId, gameId)` (link options)   | `clipPermalink(clipId, gameSlug)` (href string) |
 * | `useOpenClipDialog()`                            | `useOpenClipDialog()` (same call shape)      |
 * | `ensureClipForPermalink(qc, clipId, gameId, preload)` (loader) | `getClipForPermalink(clipId, gameSlug)` (a `query` the permalink page reads; route `preload` uses `getClip`) |
 */

/** Every clip lives under its game, or under the uncategorised group. */
export function clipPermalink(clipId: string, gameSlug: string | null): string {
  return clipHref(gameSlug, clipId)
}

export interface OpenClipDialogOptions {
  replace?: boolean
}

/**
 * Opens the clip viewer over the current page (`?clip=<id>`). The address
 * bar shows the clip's permalink while the page underneath stays mounted;
 * the address masking is the same one the settings overlay uses
 * (`settingsHistory`), and closing the viewer drops it with the `clip` param.
 */
export function useOpenClipDialog(): (
  clipId: string,
  gameSlug: string | null,
  options?: OpenClipDialogOptions,
) => void {
  const navigate = useNavigate()
  const location = useLocation()
  return (clipId, gameSlug, options = {}) => {
    const search = new URLSearchParams(location.search)
    search.set("clip", clipId)
    const state: SettingsHistoryState = {
      settingsMask: clipPermalink(clipId, gameSlug),
    }
    navigate(`${location.pathname}?${search.toString()}${location.hash}`, {
      state,
      replace: options.replace ?? false,
      scroll: false,
      resolve: false,
    })
  }
}

/**
 * The clip permalink page's read. A clip the viewer can't see, or one that
 * no longer exists, redirects to the game page instead of rendering an
 * error, with a toast saying why. Give the route `preload: ({ params }) =>
 * void getClip(params.clipId)` (not this query) so a hover preload of an
 * unavailable clip stays silent; this read then reuses that fetch.
 */
export const getClipForPermalink = query(
  async (clipId: string, gameSlug: string): Promise<Clip> => {
    try {
      return await getClip(clipId)
    } catch (error) {
      if (isApiError(error) && [401, 403, 404].includes(error.status)) {
        // The fixed id keeps a repeated load from stacking duplicate toasts.
        toast.error(t("This clip is no longer available."), {
          id: "clip-unavailable",
        })
        throw redirect(gameHref(gameSlug))
      }
      throw error
    }
  },
  clipKeys.permalink,
)
