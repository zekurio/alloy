import { For, Show } from "solid-js"

import { cn } from "@/ui/lib/utils"

/**
 * Renders a clip's structured hashtags as a row of chips, each linking to the
 * dedicated `/tags/:tag` page. Renders nothing when the clip has no tags.
 */
export function ClipTagsRow(props: { tags: string[]; class?: string }) {
  return (
    <Show when={props.tags.length > 0}>
      <div class={cn("flex flex-wrap items-center gap-1.5", props.class)}>
        <For each={props.tags}>
          {(tag) => (
            <a
              href={`/tags/${encodeURIComponent(tag)}`}
              class={cn(
                "inline-flex h-7 items-center rounded-lg border border-border bg-surface-raised px-2.5 text-sm font-medium",
                "text-foreground-muted transition-colors hover:border-border-strong hover:text-foreground",
              )}
            >
              {"#"}
              {tag}
            </a>
          )}
        </For>
      </div>
    </Show>
  )
}
