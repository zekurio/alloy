import { t } from "@alloy/i18n"
import { query, revalidate } from "@solidjs/router"
import { createMemo, type Accessor } from "solid-js"

import { api } from "@/api/client"
import type {
  Clip,
  ClipPage,
  MediaFilter,
  QueueClip,
  UpdateClipRequest,
} from "@/api/schema.gen"
import { toast } from "@/ui/lib/toast"

import { createChannel } from "./channel"
import { clientLogger } from "./client-log"
import {
  cachedQueryValue,
  hasQueryEntry,
  setQueryValue,
} from "./clip-query-cache"
import { clipKeys } from "./clip-query-keys"
import { errorMessage } from "./error-message"
import {
  createInfiniteList,
  type InfiniteList,
  type ListEdit,
} from "./infinite-list"
import { retryRateLimited } from "./retry-rate-limited"
import { usePolling } from "./use-polling"
import { invalidateStorageUsage, userKeys } from "./user-queries"

/**
 * Clip reads and writes.
 *
 * Reads are router `query` functions; read them through `createMemo` under a
 * `<Loading>`. Writes are plain async functions that do the request and then
 * the cache work: they emit on `clipListEdits` (every mounted clip list
 * applies it in place), replace or revalidate the detail read, and revalidate
 * list keys only when membership changed. Wrap them in an `action` or call
 * them from a handler; they reject like `mutateAsync` did, except the three
 * that toast their own failure (noted on each).
 *
 * | Legacy                                          | New                                                  |
 * | ----------------------------------------------- | ---------------------------------------------------- |
 * | `useClipQuery(id)`, `clipDetailQueryOptions(id)` | `getClip(id)`                                       |
 * | `refetchInterval` while `encodeActive`          | `useClipEncodePolling(() => clip())`                 |
 * | `seedClipDetailInCache(qc, row)`                | `seedClipDetailInCache(row)`                         |
 * | `warmClipDetailCache(qc, row)`                  | `warmClipDetailCache(row)`                           |
 * | `userClipsInfiniteQueryOptions(h, sort)`        | `createUserClipsList(() => ({ username, sort }))`; page read `getUserClipsPage(h, sort, cursor)` |
 * | `profileMediaQueryOptions(h, params)`           | `createProfileMediaList(() => ({ username, params }))`; page read `getProfileMediaPage(h, params, cursor)` |
 * | `flattenUserClipPages(pages)`                   | gone: `list.items()` is already flat and deduplicated |
 * | `useUploadQueueQuery({ enabled })`              | `useUploadQueueStream()` + `uploadQueue()` (clip-queue-stream) |
 * | `useUpdateClipMutation`                         | `updateClip(clipId, input)`                          |
 * | `useTrimClipMutation`                           | `trimClip(clipId, { startMs, endMs })`               |
 * | `useUpdateClipImageMutation`                    | `updateClipImage(clipId, file, sourceVersion)`       |
 * | `useReEncodeClipMutation`                       | `reEncodeClip(clipId)` (toasts, never rejects)       |
 * | `useReannounceClipMutation`                     | `reannounceClip(clipId)` (toasts, never rejects)     |
 * | `useSetClipPosterMutation`                      | `setClipPoster(clipId, timeMs)`                      |
 * | `useDeleteClipMutation`                         | `deleteClip(clipId)`                                 |
 * | `useInvalidateClips()`                          | `invalidateClips` (a plain function)                 |
 * | `patchClipInCaches` / `removeClipFromCaches`    | `clipListEdits.emit({ id, patch })` / `({ id, remove: true })` |
 * | `ClipRow`, `UserClip`, `UpdateClipInput`        | same names, aliases of v1 `Clip` / `UpdateClipRequest` |
 */

/** Legacy name of the v1 `Clip`. */
export type ClipRow = Clip
/** Legacy name of a clip in a user's media listing; v1 lists full clips. */
export type UserClip = Clip
/** Legacy name of the v1 `UpdateClipRequest`. */
export type UpdateClipInput = UpdateClipRequest

export type { Clip, ClipPage, QueueClip }
export { clipKeys }

/**
 * In-place edits for every mounted clip list (feeds, tags, profiles, the
 * library). Pass it as `edits` to `createInfiniteList`; emit after a write:
 *
 *   clipListEdits.emit({ id, patch: { title } })
 *   clipListEdits.emit({ id, remove: true })
 */
export const clipListEdits = createChannel<ListEdit<Clip>>()

// Other families' prefixes, spelled here so this module imports none of the
// list modules (they import `clipListEdits` from here).
const FEED_KEY = "feed/"
const TAG_KEY = "tags/"
const SEARCH_KEY = "search/"
const GAME_KEY = "games/"

// ---------------------------------------------------------------------------
// Detail

/** One clip by id, with `mentions`. 401/403/404 reject with `ApiError`. */
export const getClip = query(
  (clipId: string): Promise<Clip> => api.getClip({ path: { clipId } }),
  clipKeys.detail,
)

/** How often a clip that is still encoding re-polls (legacy refetchInterval). */
export const CLIP_ENCODE_POLL_MS = 2500

/**
 * Re-polls a clip's detail read every 2.5 s while its encode is active, so
 * the viewer and editor follow a trim or re-encode until it publishes. The
 * refetch is quiet: the clip stays on screen.
 *
 *   const clip = createMemo(() => getClip(props.clipId))
 *   useClipEncodePolling(clip)
 */
export function useClipEncodePolling(
  clip: Accessor<Pick<Clip, "id" | "encodeActive"> | null | undefined>,
): void {
  const encodingId = createMemo(() => {
    const row = clip()
    return row?.encodeActive ? row.id : null
  })
  usePolling(
    () => encodingId() !== null,
    CLIP_ENCODE_POLL_MS,
    () => {
      const clipId = encodingId()
      if (clipId) revalidate(getClip.keyFor(clipId))
    },
  )
}

/**
 * Puts a clip row from a list into the detail cache when nothing is there
 * yet, so opening it renders at once. List rows lack `mentions`; the seed
 * reads as the clip until the detail read is fetched or revalidated.
 */
export function seedClipDetailInCache(row: Clip): void {
  if (hasQueryEntry(getClip, row.id)) return
  setQueryValue(getClip, [row.id], row)
}

const warming = new Set<string>()

/**
 * Seeds the detail cache from a list row and fetches the full clip in the
 * background, replacing the seed when it lands. Call on hover/focus of a
 * clip card.
 */
export function warmClipDetailCache(row: Clip): void {
  seedClipDetailInCache(row)
  if (warming.has(row.id)) return
  warming.add(row.id)
  api
    .getClip({ path: { clipId: row.id } })
    .then((fresh) => setQueryValue(getClip, [row.id], fresh))
    .catch((cause: unknown) => {
      // The viewer's own read reports a real failure.
      clientLogger.warn(`[clips] Failed to warm clip ${row.id}.`, cause)
    })
    .finally(() => warming.delete(row.id))
}

/** Shows a server-returned clip everywhere it is loaded. */
function applyClipRow(row: Clip): void {
  clipListEdits.emit({ id: row.id, patch: row })
  if (hasQueryEntry(getClip, row.id)) setQueryValue(getClip, [row.id], row)
}

// ---------------------------------------------------------------------------
// Lists

// The server's maximum page size for user media listings.
const USER_CLIPS_PAGE_LIMIT = 50
const PROFILE_MEDIA_PAGE_LIMIT = 30

export type UserClipsSort = "recent" | "oldest"

/** Filters of a profile's media tabs (legacy `ProfileMediaParams`). */
export interface ProfileMediaParams {
  tab?: "all" | "tagged"
  media?: MediaFilter
  sort?: "recent" | "oldest" | "views"
  /** Game slug. */
  game?: string
}

/** One page of a profile's media; `cursor` is null for the first page. */
export const getProfileMediaPage = query(
  (
    username: string,
    params: ProfileMediaParams,
    cursor: string | null,
  ): Promise<ClipPage> =>
    api.listUserClips({
      path: { username },
      query: {
        tab: params.tab,
        media: params.media,
        sort: params.sort,
        game: params.game,
        limit: PROFILE_MEDIA_PAGE_LIMIT,
        cursor: cursor ?? undefined,
      },
    }),
  clipKeys.profileMedia,
)

export interface ProfileMediaListInput {
  username: string
  params: ProfileMediaParams
}

/** A profile media tab as a "load more" list that follows clip edits. */
export function createProfileMediaList(
  input: Accessor<ProfileMediaListInput>,
): InfiniteList<Clip> {
  return createInfiniteList({
    page: (cursor) => {
      const { username, params } = input()
      return getProfileMediaPage(username, params, cursor)
    },
    id: (clip) => clip.id,
    edits: clipListEdits,
  })
}

/**
 * One page of every clip a user uploaded, all media kinds, in listing order
 * (the library). `cursor` is null for the first page.
 */
export const getUserClipsPage = query(
  (
    username: string,
    sort: UserClipsSort,
    cursor: string | null,
  ): Promise<ClipPage> =>
    api.listUserClips({
      path: { username },
      query: {
        media: "all",
        sort,
        limit: USER_CLIPS_PAGE_LIMIT,
        cursor: cursor ?? undefined,
      },
    }),
  clipKeys.userClips,
)

export interface UserClipsListInput {
  username: string
  sort?: UserClipsSort
}

/** A user's uploads as a "load more" list that follows clip edits. */
export function createUserClipsList(
  input: Accessor<UserClipsListInput>,
): InfiniteList<Clip> {
  return createInfiniteList({
    page: (cursor) => {
      const { username, sort } = input()
      return getUserClipsPage(username, sort ?? "recent", cursor)
    },
    id: (clip) => clip.id,
    edits: clipListEdits,
  })
}

// ---------------------------------------------------------------------------
// Invalidation

/**
 * Refetches every clip read and everything a clip change can reshape: feeds,
 * tag pages, search, game counts, storage usage. Lists on screen start over
 * from page one, so prefer an edit on `clipListEdits` when only fields of
 * known clips changed.
 */
export function invalidateClipCaches(): void {
  revalidate([
    clipKeys.all,
    FEED_KEY,
    TAG_KEY,
    SEARCH_KEY,
    GAME_KEY,
    userKeys.storage,
  ])
}

/**
 * The legacy `useInvalidateClips()` result: refetches the clip family and
 * storage usage (an upload finished or was removed).
 */
export function invalidateClips(): void {
  revalidate([clipKeys.all, userKeys.storage])
}

/** Lists whose membership depends on privacy, game or tags. */
function revalidateListingsOf(input: UpdateClipRequest): void {
  if (
    input.privacy === undefined &&
    input.gameId === undefined &&
    input.tags === undefined
  ) {
    return
  }
  revalidate([FEED_KEY, TAG_KEY, SEARCH_KEY, GAME_KEY])
}

// ---------------------------------------------------------------------------
// Writes

/** The fields of an update that are also clip fields, for the optimistic edit. */
function optimisticPatch(input: UpdateClipRequest): Partial<Clip> {
  const patch: Partial<Clip> = {}
  if (input.title !== undefined) patch.title = input.title
  if (input.description !== undefined) {
    patch.description = input.description || null
  }
  if (input.privacy !== undefined) patch.privacy = input.privacy
  if (input.gameId !== undefined) patch.gameId = input.gameId
  if (input.tags !== undefined) patch.tags = input.tags
  return patch
}

/**
 * Saves clip metadata. Lists show the change at once; the server's row
 * replaces it (fields it reshaped, e.g. null for an empty description). A
 * privacy, game or tag change refetches the feeds and pages it reshapes. On
 * failure the lists are refetched and the error is rethrown.
 */
export async function updateClip(
  clipId: string,
  input: UpdateClipRequest,
): Promise<Clip> {
  clipListEdits.emit({ id: clipId, patch: optimisticPatch(input) })
  let row: Clip
  try {
    row = await api.updateClip({ path: { clipId }, body: input })
  } catch (cause) {
    invalidateClipCaches()
    throw cause
  }
  applyClipRow(row)
  revalidateListingsOf(input)
  return row
}

/**
 * Re-trims a clip. It flips to processing; `useClipEncodePolling` follows
 * the detail until the trimmed media is published.
 */
export async function trimClip(
  clipId: string,
  range: { startMs: number; endMs: number },
): Promise<Clip> {
  const row = await api.trimClip({ path: { clipId }, body: range })
  applyClipRow(row)
  invalidateStorageUsage()
  return row
}

/** Replaces a screenshot's image with an edited one. */
export async function updateClipImage(
  clipId: string,
  file: Blob,
  sourceVersion: string,
): Promise<Clip> {
  const row = await retryRateLimited(() =>
    api.replaceClipImage({
      path: { clipId },
      query: { sourceVersion },
      body: file,
    }),
  )
  applyClipRow(row)
  invalidateStorageUsage()
  return row
}

const ENCODE_FIELDS = [
  "status",
  "encodeActive",
  "encodeProgress",
  "encodeStage",
  "encodeTier",
  "encodeTierIndex",
  "encodeTierCount",
  "failureReason",
] as const

type EncodeFields = Pick<Clip, (typeof ENCODE_FIELDS)[number]>

/**
 * Re-runs media processing. Shows the clip as encoding at once (a ready clip
 * stays playable from its committed media; a failed one goes back to
 * processing), then the server's row. Toasts a failure, puts the previous
 * state back and resolves null; never rejects.
 */
export async function reEncodeClip(clipId: string): Promise<Clip | null> {
  const current = cachedQueryValue(getClip, clipId)
  let previous: EncodeFields | null = null
  if (current) {
    previous = {
      status: current.status,
      encodeActive: current.encodeActive,
      encodeProgress: current.encodeProgress,
      encodeStage: current.encodeStage,
      encodeTier: current.encodeTier,
      encodeTierIndex: current.encodeTierIndex,
      encodeTierCount: current.encodeTierCount,
      failureReason: current.failureReason,
    }
  }
  const pending: Partial<Clip> = {
    encodeActive: true,
    encodeProgress: 0,
    encodeStage: null,
    encodeTier: null,
    encodeTierIndex: null,
    encodeTierCount: null,
    failureReason: null,
  }
  if (current?.status === "failed") pending.status = "processing"
  // Like the legacy cache lookup, only a clip whose state is known here is
  // shown as encoding before the server answers.
  if (current) {
    clipListEdits.emit({ id: clipId, patch: pending })
    setQueryValue(getClip, [clipId], { ...current, ...pending })
  }
  try {
    const row = await api.reEncodeClip({ path: { clipId } })
    applyClipRow(row)
    invalidateStorageUsage()
    return row
  } catch (cause) {
    if (current && previous) {
      clipListEdits.emit({ id: clipId, patch: previous })
      setQueryValue(getClip, [clipId], current)
    }
    toast.error(errorMessage(cause, t("Couldn't start re-encode")))
    return null
  }
}

/**
 * Queues the clip's webhook announcement again. Toasts the outcome and
 * resolves whether it worked; never rejects.
 */
export async function reannounceClip(clipId: string): Promise<boolean> {
  try {
    await api.reannounceClip({ path: { clipId } })
    toast.success(t("Clip announcement queued"))
    return true
  } catch (cause) {
    toast.error(errorMessage(cause, t("Couldn't reannounce clip")))
    return false
  }
}

/**
 * Picks the poster frame. `thumbVersion` changes with it, so cards and
 * players pick up the new poster from the edit.
 */
export async function setClipPoster(
  clipId: string,
  timeMs: number,
): Promise<Clip> {
  const row = await api.setClipPoster({ path: { clipId }, body: { timeMs } })
  applyClipRow(row)
  return row
}

/**
 * Deletes a clip. It leaves every list at once; on failure the lists are
 * refetched (bringing it back) and the error is rethrown. Counts that
 * include it (storage, games, profile) refetch.
 */
export async function deleteClip(clipId: string): Promise<void> {
  clipListEdits.emit({ id: clipId, remove: true })
  try {
    await api.deleteClip({ path: { clipId } })
  } catch (cause) {
    invalidateClipCaches()
    throw cause
  }
  revalidate([userKeys.storage, userKeys.profile, GAME_KEY, FEED_KEY + "chips"])
}
