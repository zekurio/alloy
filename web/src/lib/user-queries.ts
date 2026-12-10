import { query, revalidate } from "@solidjs/router"
import type { Accessor } from "solid-js"

import { api, isApiError } from "@/api/client"
import type {
  ProfileGame,
  ProfileGamePage,
  ProfileViewer,
  StorageUsage,
  UserProfile,
  UserRelationship,
  UserSummary,
} from "@/api/schema.gen"

import { setQueryValue } from "./clip-query-cache"
import { clipKeys } from "./clip-query-keys"
import { createInfiniteList, type InfiniteList } from "./infinite-list"

/**
 * Reads about users: profiles, the viewer's relation to them, their games,
 * user search, and the signed-in user's storage usage.
 *
 * | Legacy                                   | New                                         |
 * | ---------------------------------------- | ------------------------------------------- |
 * | `useUserProfileQuery(h)`, `userProfileQueryOptions(h)` | `getUserProfile(h)`           |
 * | `useUserProfileViewerQuery(h)`, `userProfileViewerQueryOptions(h)` | `getUserProfileViewer(h)` (v1 `getUserRelationship`) |
 * | `setProfileViewerInCache(qc, h, viewer)` | `setProfileViewerInCache(h, viewer)`        |
 * | `profileGamesQueryOptions(h)` (offset)   | `getProfileGamesPage(h, cursor)`, `createProfileGamesList(() => h)` |
 * | `useUserSearchQuery(q)`                  | `searchUsers(q)`                            |
 * | `invalidateStorageUsage(qc)`             | `invalidateStorageUsage()`                  |
 * | `invalidateProfileIdentityCaches(qc)`    | `invalidateProfileIdentityCaches()`         |
 * | `userKeys.storage()` (array)             | `userKeys.storage` (string; or `getStorageUsage.key`) |
 * | storage-quota's inline storage query     | `getStorageUsage()`                         |
 */

/** `query` names of the user family; `all` is the shared prefix. */
export const userKeys = {
  all: "users/",
  profile: "users/profile",
  profileViewer: "users/relationship",
  search: "users/search",
  storage: "users/storage",
  profileGames: "users/games",
} as const

// Other families' prefixes, spelled here so this module imports none of
// their query modules (clip-queries imports this one).
const FEED_KEY = "feed/"
const GAME_KEY = "games/"
const SEARCH_KEY = "search/"

const PROFILE_GAMES_PAGE_LIMIT = 24

/** The signed-in user's storage use and quota (`GET /me/storage`). */
export const getStorageUsage = query(
  (): Promise<StorageUsage> => api.getMyStorage(),
  userKeys.storage,
)

/** Refetches the storage usage after an upload, delete or re-encode. */
export function invalidateStorageUsage(): void {
  revalidate(userKeys.storage)
}

/** A user's public profile and counts. A 404 rejects with `ApiError`. */
export const getUserProfile = query(
  (username: string): Promise<UserProfile> =>
    api.getUserProfile({ path: { username } }),
  userKeys.profile,
)

/**
 * The viewer's relation to a profile (self, blocked, blocked by). Signed out,
 * the server answers 401; that reads as `{ viewer: null, counts: null }`.
 */
export const getUserProfileViewer = query(
  async (username: string): Promise<UserRelationship> => {
    try {
      return await api.getUserRelationship({ path: { username } })
    } catch (error) {
      if (isApiError(error) && error.status === 401) {
        return { viewer: null, counts: null }
      }
      throw error
    }
  },
  userKeys.profileViewer,
)

/** Shows a new viewer relation at once, after a block or unblock. */
export function setProfileViewerInCache(
  username: string,
  viewer: ProfileViewer,
  counts: UserRelationship["counts"] = null,
): void {
  setQueryValue(getUserProfileViewer, [username], {
    viewer,
    counts,
  })
}

/** One page of the games a user has clipped, newest clip first. */
export const getProfileGamesPage = query(
  (username: string, cursor: string | null): Promise<ProfileGamePage> =>
    api.listUserGames({
      path: { username },
      query: { limit: PROFILE_GAMES_PAGE_LIMIT, cursor: cursor ?? undefined },
    }),
  userKeys.profileGames,
)

/** The profile games grid as a "load more" list; read under `<Loading>`. */
export function createProfileGamesList(
  username: Accessor<string>,
): InfiniteList<ProfileGame> {
  return createInfiniteList({
    page: (cursor) => getProfileGamesPage(username(), cursor),
    id: (game) => game.id,
  })
}

/**
 * Users whose username starts with `q` (mention picker). An empty query
 * resolves to no users without a request.
 */
export const searchUsers = query(async (q: string): Promise<UserSummary[]> => {
  const trimmed = q.trim()
  if (!trimmed) return []
  const result = await api.listUsers({ query: { q: trimmed } })
  return result.items
}, userKeys.search)

/**
 * Refetches everything that shows a user's name or avatar, after the
 * signed-in user changed theirs.
 */
export function invalidateProfileIdentityCaches(): void {
  revalidate([userKeys.all, clipKeys.all, FEED_KEY, GAME_KEY, SEARCH_KEY])
}

export type { ProfileViewer, UserProfile, UserRelationship }
