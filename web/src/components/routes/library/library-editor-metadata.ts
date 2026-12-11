import type { Accessor } from "solid-js"

import type { GameRef, UserSummary } from "@/api/schema.gen"

/** The draft fields `ClipMetadataEditor` edits, as `useClipMetadataDraft` returns them. */
export type LibraryMetadataDraft = {
  title: Accessor<string>
  setTitle: (value: string) => void
  description: Accessor<string>
  setDescription: (value: string) => void
  game: Accessor<GameRef | null>
  setGame: (value: GameRef | null) => void
  mentions: Accessor<UserSummary[]>
  setMentions: (value: UserSummary[]) => void
  tags: Accessor<string[]>
  setTags: (value: string[]) => void
}

/**
 * The editor's value/handler props for a draft. The values are getters, so
 * spreading the result into `ClipMetadataEditor` keeps them reactive.
 */
export function clipMetadataEditorFields(draft: LibraryMetadataDraft) {
  return {
    get title() {
      return draft.title()
    },
    onTitleChange: draft.setTitle,
    get description() {
      return draft.description()
    },
    onDescriptionChange: draft.setDescription,
    get game() {
      return draft.game()
    },
    onGameChange: draft.setGame,
    get mentions() {
      return draft.mentions()
    },
    onMentionsChange: draft.setMentions,
    get tags() {
      return draft.tags()
    },
    onTagsChange: draft.setTags,
  }
}
