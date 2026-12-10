import { createMemo, createSignal, type Accessor } from "solid-js"

import type { GameRef, UserSummary } from "@/api/schema.gen"
import {
  CLIP_DESCRIPTION_MAX,
  normalizeClipDescription,
  normalizeClipTitle,
} from "@/lib/clip-fields"

// The clip editors (server clip dialog, web upload, and the metadata sheet)
// all drive the same title/description/game/mentions/tags form. Tags are
// canonical `string[]` here to match ClipMetadataEditor; callers that keep a
// space-separated string convert at the edge.
export interface ClipMetadataDraftValues {
  title: string
  description: string
  game: GameRef | null
  mentions: UserSummary[]
  tags: string[]
}

// Only the fields needed to tell a draft apart from what's saved. Callers whose
// saved snapshot lives elsewhere (the query cache) pass it here so dirty
// tracking follows the real source of truth without a shadow copy.
export interface ClipMetadataBaseline {
  title: string
  description: string
  gameId: string | null
  mentionIds: string[]
  tags: string[]
}

/**
 * One draft field: it follows `initial` until it is edited, then keeps the
 * edit. Wrapped in an object so `null` (no game) still counts as an edit.
 */
function draftField<T>(initial: Accessor<T>) {
  const [edit, setEdit] = createSignal<{ value: T } | null>(null)
  return {
    value: (): T => {
      const edited = edit()
      return edited ? edited.value : initial()
    },
    set: (value: T) => setEdit({ value }),
  }
}

/**
 * Owns the clip-metadata draft: the editable fields plus the normalized values,
 * validation, and per-field dirty tracking every editor recomputes by hand.
 *
 * Every field follows `initial` until it is edited, so callers may rebuild
 * `initial` freely; editors remount per clip (keyed by id), so a new clip
 * starts a fresh draft. `baseline` is read for dirty tracking — omit it for
 * the upload flow, which has nothing to compare against and only needs the
 * normalized values and validation. Every field and flag is an accessor.
 */
export function useClipMetadataDraft(
  initial: Accessor<ClipMetadataDraftValues>,
  baseline?: Accessor<ClipMetadataBaseline | undefined>,
) {
  const titleField = draftField(() => initial().title)
  const descriptionField = draftField(() => initial().description)
  const gameField = draftField(() => initial().game)
  const mentionsField = draftField(() => initial().mentions)
  const tagsField = draftField(() => initial().tags)

  const title = titleField.value
  const description = descriptionField.value
  const mentions = mentionsField.value
  const tags = tagsField.value
  // A game the user hasn't picked keeps following `initial` after other
  // edits, so a capture's game lookup that resolves mid-edit still lands.
  // Matching by id keeps the value referentially stable while `initial` is
  // rebuilt, which the game combobox needs.
  const game = createMemo(() => gameField.value(), {
    equals: (a, b) => (a?.id ?? null) === (b?.id ?? null),
  })

  const normalizedTitle = createMemo(() => normalizeClipTitle(title()))
  const normalizedDescription = createMemo(() =>
    normalizeClipDescription(description()),
  )
  const mentionIds = createMemo(() => mentions().map((mention) => mention.id))

  const titleInvalid = () => normalizedTitle().length === 0
  const descriptionInvalid = () =>
    normalizedDescription().length > CLIP_DESCRIPTION_MAX

  const saved = () => baseline?.()
  // An empty title is invalid rather than a savable change: excluding it keeps
  // "dirty" meaning "has pending edits", matching every editor's save guard.
  const titleChanged = createMemo(() => {
    const base = saved()
    return (
      base !== undefined &&
      normalizedTitle().length > 0 &&
      normalizedTitle() !== normalizeClipTitle(base.title)
    )
  })
  const descriptionChanged = createMemo(() => {
    const base = saved()
    return (
      base !== undefined &&
      normalizedDescription() !== normalizeClipDescription(base.description)
    )
  })
  const gameChanged = createMemo(() => {
    const base = saved()
    return base !== undefined && (game()?.id ?? null) !== base.gameId
  })
  const mentionsChanged = createMemo(() => {
    const base = saved()
    return base !== undefined && !sameIdSet(mentionIds(), base.mentionIds)
  })
  const tagsChanged = createMemo(() => {
    const base = saved()
    return base !== undefined && !sameIdSet(tags(), base.tags)
  })
  const dirty = createMemo(
    () =>
      titleChanged() ||
      descriptionChanged() ||
      gameChanged() ||
      mentionsChanged() ||
      tagsChanged(),
  )

  return {
    setTitle: titleField.set,
    setDescription: descriptionField.set,
    setGame: gameField.set,
    setMentions: mentionsField.set,
    setTags: tagsField.set,
    title,
    description,
    game,
    mentions,
    tags,
    normalizedTitle,
    normalizedDescription,
    mentionIds,
    titleInvalid,
    descriptionInvalid,
    titleChanged,
    descriptionChanged,
    gameChanged,
    mentionsChanged,
    tagsChanged,
    dirty,
  }
}

export type ClipMetadataDraft = ReturnType<typeof useClipMetadataDraft>

function sameIdSet(a: string[], b: string[]): boolean {
  if (a.length !== b.length) return false
  const set = new Set(a)
  for (const id of b) if (!set.has(id)) return false
  return true
}
