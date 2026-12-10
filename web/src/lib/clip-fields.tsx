import { t } from "@alloy/i18n"
import type { Component } from "solid-js"

import type { ClipPrivacy } from "@/api/schema.gen"
import { GlobeIcon, type IconProps, Link2Icon, LockIcon } from "@/ui/icons"

import { normalizeTags, sanitizeTag } from "./contracts"

// Re-exported so callers keep a single import surface for clip field helpers;
// the canonical tag logic lives in contracts (shared with the server).
export { sanitizeTag }

// The server's limits (api/openapi.yaml, UpdateClipRequest).
export const CLIP_TITLE_MAX = 100
export const CLIP_DESCRIPTION_MAX = 2000

export function normalizeClipTitle(value: string): string {
  return value.trim()
}

export function normalizeClipDescription(value: string): string {
  return value.trim()
}

export function nullableClipDescription(value: string): string | null {
  const description = normalizeClipDescription(value)
  return description.length > 0 ? description : null
}

/**
 * Parse a free-form hashtag string ("#ace #ranked") into the canonical tag
 * list. Splits on whitespace/commas then sanitizes/dedupes via the shared
 * normalizer.
 */
export function parseTagString(value: string): string[] {
  return normalizeTags(value.split(/[\s,]+/))
}

/** Join a tag list back into a space-separated hashtag string. */
export function formatTags(tags: string[]): string {
  return tags.join(" ")
}

export interface PrivacyOption {
  value: ClipPrivacy
  label: string
  /** Render as `<Dynamic component={option.icon} class="size-4" />`. */
  icon: Component<IconProps>
}

export const PRIVACY_BY_VALUE = {
  public: { value: "public", label: t("Public"), icon: GlobeIcon },
  unlisted: { value: "unlisted", label: t("Unlisted"), icon: Link2Icon },
  private: { value: "private", label: t("Private"), icon: LockIcon },
} satisfies Record<ClipPrivacy, PrivacyOption>
