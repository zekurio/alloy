import { query, revalidate } from "@solidjs/router"

/**
 * Direct access to the router's `query` cache, for the few places that write
 * a known value instead of refetching (the legacy `setQueryData`). Each
 * helper takes the `query` function and its arguments, so the value type is
 * the query's own:
 *
 *   setQueryValue(getClip, [clipId], row)
 *   cachedQueryValue(getClip, clipId) // Clip | undefined
 *
 * The legacy clip cache patchers are gone. Lists change in place through
 * `clipListEdits` (clip-queries.ts), which every mounted `createInfiniteList`
 * of clips listens to; a detail read is replaced with `setQueryValue`.
 *
 * | Legacy                                | New                                            |
 * | ------------------------------------- | ---------------------------------------------- |
 * | `patchClipInCaches(qc, id, patch)`    | `clipListEdits.emit({ id, patch })` (+ `setQueryValue(getClip, [id], row)` for the detail) |
 * | `removeClipFromCaches(qc, id)`        | `clipListEdits.emit({ id, remove: true })`     |
 * | `findClipInCaches(qc, id)`            | `cachedQueryValue(getClip, id)` (detail only)  |
 * | `invalidateClipCaches(qc)`            | `invalidateClipCaches()` (clip-queries.ts)     |
 * | `cancelClipCaches`, `snapshotClips`, `restoreClips` | gone: a failed optimistic write calls `invalidateClipCaches()` |
 */

/** A router `query` function (`query(fn, name)`), as these helpers need it. */
export interface CachedQuery<Args extends unknown[], Value> {
  (...args: Args): Promise<Value>
  keyFor: (...args: Args) => string
}

function rawEntry(key: string): { value: unknown } | null {
  try {
    // `query.get` throws when the key was never read.
    const value: unknown = query.get(key)
    return { value }
  } catch {
    return null
  }
}

/**
 * The value a settled entry holds for these arguments, or undefined when
 * there is none or it has not resolved yet.
 */
export function cachedQueryValue<Args extends unknown[], Value>(
  fn: CachedQuery<Args, Value>,
  ...args: Args
): Value | undefined {
  const entry = rawEntry(fn.keyFor(...args))
  // SAFETY: the entry under `fn.keyFor(args)` only ever holds what `fn`
  // resolved with, or what `setQueryValue` stored with the same type.
  return entry?.value as Value | undefined
}

/** Whether the cache holds an entry for these arguments at all. */
export function hasQueryEntry<Args extends unknown[], Value>(
  fn: CachedQuery<Args, Value>,
  ...args: Args
): boolean {
  return rawEntry(fn.keyFor(...args)) !== null
}

/**
 * Replaces the value of an entry and tells the components reading it,
 * without a request: the router's `query.set` alone stores the value but
 * leaves mounted readers on the old one, and a non-forcing `revalidate`
 * re-runs them against the fresh entry.
 */
export function setQueryValue<Args extends unknown[], Value>(
  fn: CachedQuery<Args, Value>,
  args: Args,
  value: Value,
): void {
  const key = fn.keyFor(...args)
  query.set<unknown>(key, value)
  revalidate(key, false)
}
