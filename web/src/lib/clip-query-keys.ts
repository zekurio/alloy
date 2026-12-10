/**
 * Router `query` names of the clip family. The router invalidates by key
 * prefix (`revalidate("clips/")` hits every entry whose key starts with it),
 * so each family shares one prefix and `all` is that prefix.
 *
 * Kept apart from `clip-queries.ts` so `user-queries.ts` can name the clip
 * family without an import cycle.
 *
 * | Legacy                         | New                                  |
 * | ------------------------------ | ------------------------------------ |
 * | `clipKeys.all` (array)         | `clipKeys.all` (`"clips/"`)          |
 * | `clipKeys.detail(id)`          | `getClip.keyFor(id)` (clip-queries)  |
 * | `clipKeys.details()`           | `clipKeys.detail`                    |
 * | `clipKeys.infinite()`/lists()  | `clipKeys.userClips`, `.profileMedia`|
 * | `clipKeys.queue()`             | gone: `uploadQueue()` in clip-queue-stream |
 */
export const clipKeys = {
  all: "clips/",
  /** `getClip`: one clip by id. */
  detail: "clips/detail",
  /** `getClipForPermalink`: the permalink route's read, which redirects. */
  permalink: "clips/permalink",
  /** `getUserClipsPage`: every clip a user uploaded (the library). */
  userClips: "clips/user",
  /** `getProfileMediaPage`: a profile's clips/screenshots tabs. */
  profileMedia: "clips/profile-media",
} as const
