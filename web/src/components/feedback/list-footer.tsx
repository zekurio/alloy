import { createEffect, Show } from "solid-js"

import { t } from "@/i18n"
import type { InfiniteList } from "@/lib/infinite-list"
import { Button } from "@/ui/components/button"
import { Spinner } from "@/ui/components/spinner"
import { AlertCircleIcon, RefreshCcwIcon } from "@/ui/icons"

type ListFooterProps = {
  list: Pick<
    InfiniteList<unknown>,
    "hasMore" | "loadingMore" | "refreshing" | "loadMoreError" | "loadMore"
  >
  errorTitle: string
  auto?: boolean
}

/** A keyboard-accessible continuation, also usable without IntersectionObserver. */
export function ListFooter(props: ListFooterProps) {
  return (
    <Show when={props.list.hasMore() || props.list.refreshing()}>
      <ListControls {...props} />
    </Show>
  )
}

function ListControls(props: ListFooterProps) {
  let target: HTMLDivElement | undefined
  const busy = () => props.list.loadingMore() || props.list.refreshing()
  const failed = () => !busy() && Boolean(props.list.loadMoreError())

  // Observe afresh after a page lands. Short or filtered pages can leave
  // the footer in view without crossing the intersection threshold again.
  createEffect(
    () => props.auto && !busy() && !failed() && props.list.hasMore(),
    (enabled) => {
      if (!enabled || !target || !globalThis.IntersectionObserver) return
      const observer = new IntersectionObserver(
        (entries) => {
          if (entries[0]?.isIntersecting && !busy() && !failed())
            void props.list.loadMore()
        },
        { rootMargin: "800px" },
      )
      observer.observe(target)
      return () => observer.disconnect()
    },
  )

  return (
    <div
      ref={target}
      class="flex flex-wrap items-center justify-center gap-3 py-4"
    >
      <Show when={failed()}>
        <span
          role="alert"
          class="text-foreground-muted flex items-center gap-2 text-sm"
        >
          <AlertCircleIcon class="text-destructive size-4 shrink-0" />
          {props.errorTitle}
        </span>
      </Show>
      <Button
        type="button"
        variant="outline"
        disabled={busy()}
        onClick={() => void props.list.loadMore()}
      >
        <Show
          when={busy()}
          fallback={
            <Show when={failed()} fallback={t("Load more")}>
              <RefreshCcwIcon />
              {t("Retry")}
            </Show>
          }
        >
          <Spinner aria-hidden="true" />
          {t("Loading…")}
        </Show>
      </Button>
    </div>
  )
}
