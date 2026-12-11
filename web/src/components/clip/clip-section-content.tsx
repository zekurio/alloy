import { Match, Switch } from "solid-js"

import { ClipCardList } from "@/components/clip/clip-card-list"
import type { ClipCardHiddenField } from "@/components/clip/clip-card-trigger"
import {
  ContentEmptyState,
  EmptyState,
} from "@/components/feedback/empty-state"
import type { ClipRow } from "@/lib/clip-queries"
import { LoadingState } from "@/ui/components/loading-state"
import { AlertCircleIcon } from "@/ui/icons"

type ClipSectionContentProps = {
  rows: readonly ClipRow[] | null
  error: unknown
  errorTitle: string
  emptySeed: string
  emptyTitle: string
  emptyHint?: string
  listKey: string
  isOwnedByViewer: (row: ClipRow) => boolean
  hide?: ClipCardHiddenField
}

/**
 * A section's clips, or its empty, error or loading state. Pages that read
 * their rows under a `<Loading>` pass them as soon as they are there; `null`
 * rows mean "not loaded", and show the error when one is given.
 */
export function ClipSectionContent(props: ClipSectionContentProps) {
  return (
    <Switch fallback={<LoadingState />}>
      <Match when={props.rows}>
        {(rows) => (
          <Switch>
            <Match when={rows().length === 0}>
              <ContentEmptyState
                seed={props.emptySeed}
                size="lg"
                title={props.emptyTitle}
                hint={props.emptyHint}
              />
            </Match>
            <Match when={rows().length > 0}>
              <ClipCardList
                rows={rows()}
                isOwnedByViewer={props.isOwnedByViewer}
                listKey={props.listKey}
                hide={props.hide}
              />
            </Match>
          </Switch>
        )}
      </Match>
      <Match when={props.error}>
        <EmptyState icon={AlertCircleIcon} size="md" title={props.errorTitle} />
      </Match>
    </Switch>
  )
}
