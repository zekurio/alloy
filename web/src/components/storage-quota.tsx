import { t } from "@alloy/i18n"
import { revalidate } from "@solidjs/router"
import { createMemo, Errored, Loading, onSettled } from "solid-js"

import type { StorageUsage } from "@/api/schema.gen"
import {
  formatBytes,
  storageUsagePercent,
  storageUsageTone,
  type StorageUsageTone,
} from "@/lib/storage-format"
import { getStorageUsage, userKeys } from "@/lib/user-queries"
import { Progress } from "@/ui/components/progress"
import { cn } from "@/ui/lib/utils"

export function formatUsage(usedBytes: number, quotaBytes: number | null) {
  return quotaBytes === null
    ? t("{used} used", { used: formatBytes(usedBytes) })
    : `${formatBytes(usedBytes)} / ${formatBytes(quotaBytes)}`
}

export function quotaToneClasses(tone: StorageUsageTone) {
  switch (tone) {
    case "danger":
      return {
        indicator: "bg-danger",
        text: "text-danger",
      }
    case "warning":
      return {
        indicator: "bg-warning",
        text: "text-warning",
      }
    case "normal":
      return {
        indicator: undefined,
        text: undefined,
      }
  }
}

/**
 * The storage usage for the views below. Until it loads, or when it cannot,
 * they show zero usage, as the legacy query's empty `data` did.
 */
function QuotaBoundary(props: { compact: boolean; class?: string }) {
  const usage = createMemo(() => getStorageUsage())
  const view = (value: StorageUsage | null) =>
    props.compact ? (
      <StorageQuotaCompactView usage={value} class={props.class} />
    ) : (
      <StorageQuotaView usage={value} class={props.class} />
    )
  return (
    <Errored fallback={view(null)}>
      <Loading fallback={view(null)}>{view(usage())}</Loading>
    </Errored>
  )
}

function usageState(usage: StorageUsage | null) {
  const usedBytes = usage?.usedBytes ?? 0
  const quotaBytes = usage?.quotaBytes ?? null
  return {
    usedBytes,
    quotaBytes,
    pct: storageUsagePercent(usedBytes, quotaBytes),
    tone: quotaToneClasses(storageUsageTone(usedBytes, quotaBytes)),
  }
}

function StorageQuotaView(props: {
  usage: StorageUsage | null
  class?: string
}) {
  const state = createMemo(() => usageState(props.usage))
  return (
    <div class={cn("flex flex-col gap-3 py-4", props.class)}>
      <div class="flex items-center justify-between gap-4">
        <div class="min-w-0">
          <div class="text-sm font-medium">{t("Storage")}</div>
          <p class="text-foreground-dim mt-0.5 text-xs">
            {t("Source clips count toward your quota. Encoded copies do not.")}
          </p>
        </div>
        <div
          class={cn(
            "shrink-0 text-right text-sm tabular-nums transition-colors",
            state().tone.text,
          )}
        >
          {formatUsage(state().usedBytes, state().quotaBytes)}
        </div>
      </div>
      <Progress
        value={state().pct}
        indicatorClassName={state().tone.indicator}
        aria-label={t("Storage")}
      />
    </div>
  )
}

function StorageQuotaCompactView(props: {
  usage: StorageUsage | null
  class?: string
}) {
  const state = createMemo(() => usageState(props.usage))
  return (
    <div class={cn("flex flex-col gap-1.5", props.class)}>
      <div class="flex items-center justify-between gap-2">
        <span class="text-foreground-muted text-xs font-medium max-md:text-sm">
          {t("Storage")}
        </span>
        <span
          class={cn(
            "text-2xs text-foreground-faint tabular-nums max-md:text-xs transition-colors",
            state().tone.text,
          )}
        >
          {formatUsage(state().usedBytes, state().quotaBytes)}
        </span>
      </div>
      <Progress
        value={state().pct}
        indicatorClassName={state().tone.indicator}
        aria-label={t("Storage")}
      />
    </div>
  )
}

export function StorageQuota(props: { class?: string }) {
  return <QuotaBoundary compact={false} class={props.class} />
}

export function StorageQuotaCompact(props: { class?: string }) {
  // Legacy refetched on every mount: the sidebar shows it after uploads and
  // deletes that may not have invalidated the cached value.
  onSettled(() => revalidate(userKeys.storage))
  return <QuotaBoundary compact class={props.class} />
}
