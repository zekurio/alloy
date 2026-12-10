import { t } from "@alloy/i18n"
import type { Accessor } from "solid-js"

import type { ClipPrivacy } from "@/api/schema.gen"
import { shareUrlWithFallback } from "@/lib/browser-share"
import { clipShareUrl } from "@/lib/contracts"
import { useActionFeedback } from "@/lib/use-action-feedback"

export interface ClipShareInput {
  clipId: string
  gameSlug: string | null
  title: string
  privacy: ClipPrivacy
}

/** Shares the clip's public link, or copies it where sharing is unavailable. */
export function useClipShare(input: Accessor<ClipShareInput>) {
  const { feedback, run } = useActionFeedback()

  const share = async () => {
    const { clipId, gameSlug, title, privacy } = input()
    await run(async () => {
      if (privacy === "private") throw new Error(t("Clip link is disabled"))
      const url = clipShareUrl(clipId, gameSlug, window.location.origin)
      const result = await shareUrlWithFallback(url, {
        title,
        action: "share clip link",
      })
      if (result === "failed") throw new Error(t("Couldn't share clip"))
      return result !== "cancelled"
    }, t("Couldn't share clip"))
  }

  return { feedback, share }
}
