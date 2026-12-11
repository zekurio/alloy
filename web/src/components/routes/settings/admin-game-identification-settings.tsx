import { revalidate } from "@solidjs/router"
import type { JSX } from "@solidjs/web"
import { createMemo, createSignal, onSettled, Show } from "solid-js"

import { api } from "@/api/client"
import type {
  AdminConfig,
  GameIdentificationConfig,
  GameIdentificationStatus,
  UpdateAdminGameIdentificationConfigRequest,
} from "@/api/schema.gen"
import {
  createSavedForm,
  useAdminConfigMutation,
} from "@/components/routes/settings/admin-config-context"
import { ToggleRow } from "@/components/routes/settings/admin-oidc-fields"
import {
  SettingsSections,
  SettingsSubsection,
} from "@/components/routes/settings/settings-panel"
import { useSettingsSaveBar } from "@/components/routes/settings/settings-save-context"
import { t, tp } from "@/i18n"
import { formatCalendarDate } from "@/lib/date-format"
import { errorMessage } from "@/lib/error-message"
import { getInstanceInfo } from "@/lib/instance-queries"
import {
  useActionFeedback,
  type ActionFeedback,
} from "@/lib/use-action-feedback"
import { usePolling } from "@/lib/use-polling"
import { Callout } from "@/ui/components/callout"
import { FeedbackButton } from "@/ui/components/feedback-button"
import { Input } from "@/ui/components/input"
import { Section, SectionContent } from "@/ui/components/section"
import { SettingRow, SettingRows } from "@/ui/components/setting-row"
import {
  CircleAlertIcon,
  CircleCheckIcon,
  ExternalLinkIcon,
  InfoIcon,
  Loader2Icon,
  RefreshCwIcon,
} from "@/ui/icons"

/** `GameIdentificationConfig.model` in the API contract. */
const MODEL_PATTERN =
  /^[A-Za-z0-9][A-Za-z0-9._-]{0,95}(\/[A-Za-z0-9][A-Za-z0-9._-]{0,95})?(@[A-Za-z0-9][A-Za-z0-9._-]{0,63})?$/
const MODEL_MAX_LENGTH = 200

/** How often the status is asked again while the classifier downloads. */
const DOWNLOAD_POLL_MS = 3000

type GameIdentificationDraft = { enabled: boolean; url: string; model: string }

function draftFromConfig(
  config: GameIdentificationConfig,
): GameIdentificationDraft {
  return {
    enabled: config.enabled,
    url: config.url ?? "",
    model: config.model,
  }
}

/** The URL as the server stores it: trimmed, without a trailing slash. */
function normalizedUrl(value: string): string {
  return value.trim().replace(/\/+$/, "")
}

function urlError(value: string): string | null {
  const trimmed = value.trim()
  if (!trimmed) return null
  let url: URL
  try {
    url = new URL(trimmed)
  } catch {
    return t("Enter a full URL, such as http://127.0.0.1:3003.")
  }
  if (url.protocol !== "http:" && url.protocol !== "https:")
    return t("Use an http or https URL.")
  if (url.username || url.password)
    return t("Leave the user name and password out of the URL.")
  if (url.search || url.hash || /[?#]/.test(trimmed))
    return t("Leave the query and fragment out of the URL.")
  return null
}

function modelError(value: string): string | null {
  const model = value.trim()
  if (!model) return t("Enter a Hugging Face repository or a model name.")
  if (
    /^[a-z][a-z0-9+.-]*:\/\//i.test(model) ||
    /^huggingface\.co\//i.test(model)
  )
    return t("Enter the repository as owner/name, not its web address.")
  if (model.length > MODEL_MAX_LENGTH)
    return t("Use at most {count} characters.", { count: MODEL_MAX_LENGTH })
  if (!MODEL_PATTERN.test(model))
    return t(
      "Use owner/name, optionally followed by @revision, or a plain name. Only letters, digits, dots, dashes and underscores.",
    )
  return null
}

/** The repository's page for a valid repository id; null for a plain name. */
function huggingFaceUrl(model: string): string | null {
  const [repository = "", revision] = model.trim().split("@")
  if (!repository.includes("/")) return null
  const base = `https://huggingface.co/${repository}`
  return revision ? `${base}/tree/${encodeURIComponent(revision)}` : base
}

function patchFromDraft(
  draft: GameIdentificationDraft,
  saved: GameIdentificationConfig,
): UpdateAdminGameIdentificationConfigRequest {
  const patch: UpdateAdminGameIdentificationConfigRequest = {}
  if (draft.enabled !== saved.enabled) patch.enabled = draft.enabled
  const url = normalizedUrl(draft.url)
  if (url !== (saved.url ?? "")) patch.url = url || null
  const model = draft.model.trim()
  if (model !== saved.model) patch.model = model
  return patch
}

/**
 * The classifier's state for the saved settings. Asking is what makes the
 * classifier fetch a newly chosen model, so it is asked on mount, after a
 * save, and every few seconds while it downloads.
 */
function useClassifierStatus() {
  const [status, setStatus] = createSignal<GameIdentificationStatus | null>(
    null,
  )
  const [error, setError] = createSignal<unknown>(null)
  const [checking, setChecking] = createSignal(false)
  let active = true
  let latest = 0

  async function check(): Promise<void> {
    const request = ++latest
    setChecking(true)
    try {
      const next = await api.getAdminGameIdentificationStatus()
      if (!active || request !== latest) return
      setStatus(next)
      setError(null)
    } catch (cause) {
      if (active && request === latest) setError(() => cause)
    } finally {
      if (active && request === latest) setChecking(false)
    }
  }

  onSettled(() => {
    void check()
    return () => {
      active = false
    }
  })

  usePolling(
    () => status()?.state === "downloading" && error() === null,
    DOWNLOAD_POLL_MS,
    () => {
      if (!checking()) void check()
    },
  )

  return { status, error, checking, check }
}

export function GameIdentificationSettingsContent(props: {
  config: AdminConfig
}) {
  const saved = () => props.config.gameIdentification
  const defaults = () => props.config.defaults.gameIdentification
  const classifier = useClassifierStatus()
  const saveConfig = useAdminConfigMutation(
    (body: UpdateAdminGameIdentificationConfigRequest) =>
      api.updateAdminGameIdentificationConfig({ body }),
  )
  const saving = saveConfig.isPending

  const { form, saveForm } = createSavedForm<GameIdentificationDraft>(
    () => draftFromConfig(saved()),
    {
      onSubmit: async (value, current) => {
        const invalid = urlError(value.url) ?? modelError(value.model)
        if (invalid) throw new Error(invalid)
        const updated = await saveConfig.mutateAsync(
          patchFromDraft(value, saved()),
        )
        // The upload editor reads from the instance info whether to ask.
        revalidate(getInstanceInfo.key)
        current.reset(draftFromConfig(updated.gameIdentification))
        void classifier.check()
      },
    },
  )
  const draft = () => form().values

  const urlMessage = createMemo(() => urlError(draft().url))
  const modelMessage = createMemo(() => modelError(draft().model))
  const dirty = createMemo(() => {
    const patch = patchFromDraft(draft(), saved())
    return (
      patch.enabled !== undefined ||
      patch.url !== undefined ||
      patch.model !== undefined
    )
  })

  useSettingsSaveBar(saveForm, {
    dirty,
    saving,
    valid: () => urlMessage() === null && modelMessage() === null,
  })

  return (
    <Section>
      <SectionContent class="py-0">
        <SettingsSections>
          <SettingsSubsection
            id="classifier"
            title={t("Classifier")}
            description={t(
              "When someone uploads a clip, Alloy sends a few of its frames to an alloy-ml classifier and suggests the games it recognizes.",
            )}
          >
            <SettingRows>
              <ToggleRow
                title={t("Enabled")}
                description={t(
                  "Show suggested games under the game picker of new uploads.",
                )}
                checked={draft().enabled}
                onCheckedChange={(enabled) =>
                  form().setValue("enabled", enabled)
                }
              />
              <FieldRow
                id="game-identification-url"
                title={t("Classifier URL")}
                description={t(
                  "Where alloy-ml listens. Leave empty to turn suggestions off.",
                )}
                error={urlMessage()}
              >
                <Input
                  id="game-identification-url"
                  type="url"
                  inputmode="url"
                  autocomplete="off"
                  spellcheck={false}
                  value={draft().url}
                  placeholder={defaults().url ?? "http://127.0.0.1:3003"}
                  disabled={saving()}
                  aria-invalid={urlMessage() ? "true" : undefined}
                  onInput={(event) =>
                    form().setValue("url", event.currentTarget.value)
                  }
                />
              </FieldRow>
              <FieldRow
                id="game-identification-model"
                title={t("Model")}
                description={t(
                  "A Hugging Face repository, owner/name with an optional @revision, that the classifier downloads on first use. A name without a slash is a model placed on the classifier's disk by hand.",
                )}
                error={modelMessage()}
                actions={
                  <ModelActions
                    model={draft().model}
                    valid={modelMessage() === null}
                    defaultModel={defaults().model}
                    disabled={saving()}
                    onUseDefault={() =>
                      form().setValue("model", defaults().model)
                    }
                  />
                }
              >
                <Input
                  id="game-identification-model"
                  autocomplete="off"
                  autocapitalize="off"
                  spellcheck={false}
                  maxlength={MODEL_MAX_LENGTH}
                  value={draft().model}
                  placeholder={defaults().model}
                  disabled={saving()}
                  aria-invalid={modelMessage() ? "true" : undefined}
                  onInput={(event) =>
                    form().setValue("model", event.currentTarget.value)
                  }
                />
              </FieldRow>
            </SettingRows>
          </SettingsSubsection>

          <ClassifierStatusSection
            status={classifier.status()}
            error={classifier.error()}
            check={classifier.check}
            dirty={dirty()}
          />
        </SettingsSections>
      </SectionContent>
    </Section>
  )
}

/** A text setting whose input, message and actions share the control column. */
function FieldRow(props: {
  id: string
  title: string
  description: string
  error: string | null
  actions?: JSX.Element
  children: JSX.Element
}) {
  return (
    <SettingRow
      title={props.title}
      description={props.description}
      htmlFor={props.id}
      align="start"
      stack
    >
      <div class="flex w-full flex-col gap-1.5 @lg:w-96">
        {props.children}
        <Show when={props.error}>
          {(message) => <p class="text-destructive text-2xs">{message()}</p>}
        </Show>
        {props.actions}
      </div>
    </SettingRow>
  )
}

function ModelActions(props: {
  model: string
  valid: boolean
  defaultModel: string
  disabled: boolean
  onUseDefault: () => void
}) {
  const link = () => (props.valid ? huggingFaceUrl(props.model) : null)
  const showDefault = () => props.model.trim() !== props.defaultModel
  return (
    <Show when={link() || showDefault()}>
      <div class="text-foreground-dim flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
        <Show when={link()}>
          {(href) => (
            <a
              href={href()}
              target="_blank"
              rel="noopener noreferrer"
              class="hover:text-foreground inline-flex items-center gap-1 underline underline-offset-2"
            >
              {t("View on Hugging Face")}
              <ExternalLinkIcon class="size-3" />
            </a>
          )}
        </Show>
        <Show when={showDefault()}>
          <button
            type="button"
            disabled={props.disabled}
            class="hover:text-foreground min-w-0 text-left break-all underline underline-offset-2 disabled:opacity-50"
            onClick={() => props.onUseDefault()}
          >
            {t("Use the default, {model}", { model: props.defaultModel })}
          </button>
        </Show>
      </div>
    </Show>
  )
}

function ClassifierStatusSection(props: {
  status: GameIdentificationStatus | null
  error: unknown
  check: () => Promise<void>
  dirty: boolean
}) {
  const feedback = useActionFeedback()
  const recheck = () =>
    void feedback.run(async () => {
      await props.check()
      if (props.error) throw props.error
    }, t("Couldn't check the classifier"))

  return (
    <SettingsSubsection
      id="classifier-status"
      title={t("Status")}
      description={
        props.status?.serviceVersion
          ? t("alloy-ml {version}", { version: props.status.serviceVersion })
          : undefined
      }
      action={
        <FeedbackButton
          type="button"
          variant="secondary"
          state={feedback.feedback().state}
          pendingLabel={t("Checking...")}
          successLabel={t("Checked")}
          errorLabel={checkErrorLabel(feedback.feedback())}
          onClick={recheck}
          disabled={props.status === null && props.error === null}
          class="shrink-0"
        >
          <RefreshCwIcon />
          {t("Check again")}
        </FeedbackButton>
      }
    >
      <Show when={props.dirty}>
        <p class="text-foreground-dim flex items-center gap-1.5 text-xs">
          <InfoIcon class="size-3.5 shrink-0" />
          {t("This is the status of the saved settings. Save to check yours.")}
        </p>
      </Show>
      <Show
        when={props.error === null}
        fallback={
          <Callout tone="destructive">
            <CircleAlertIcon />
            <StatusText
              title={t("Couldn't check the classifier")}
              detail={errorMessage(props.error, t("Something went wrong"))}
            />
          </Callout>
        }
      >
        <Show
          when={props.status}
          fallback={
            <p class="text-foreground-dim flex items-center gap-1.5 text-xs">
              <Loader2Icon class="size-3.5 shrink-0 animate-spin" />
              {t("Checking the classifier…")}
            </p>
          }
        >
          {(status) => <StatusBody status={status()} />}
        </Show>
      </Show>
    </SettingsSubsection>
  )
}

function checkErrorLabel(feedback: ActionFeedback): string {
  return feedback.state === "error" ? feedback.message : t("Try again")
}

function StatusBody(props: { status: GameIdentificationStatus }) {
  return (
    <>
      <Show when={props.status.state === "ready"}>
        <Callout>
          <CircleCheckIcon class="text-success" />
          <StatusText
            title={t("Ready to suggest games")}
            detail={readyDetail(props.status)}
          />
        </Callout>
      </Show>
      <Show when={props.status.state === "downloading"}>
        <Callout tone="info" role="status">
          <Loader2Icon class="text-info animate-spin" />
          <StatusText
            title={
              <span class="animate-text-shimmer">
                {t("Downloading {model}…", { model: props.status.model })}
              </span>
            }
            detail={t(
              "The classifier is fetching a couple hundred megabytes from Hugging Face, which can take a few minutes. Suggestions start working as soon as it finishes, even if you close settings.",
            )}
          />
        </Callout>
      </Show>
      <Show when={props.status.state === "failed"}>
        <Callout tone="destructive">
          <CircleAlertIcon />
          <StatusText
            title={t("Couldn't load {model}", { model: props.status.model })}
            message={props.status.message}
            detail={t(
              "Suggestions stay off until it loads. A failed download is retried when you check again after a minute.",
            )}
          />
        </Callout>
      </Show>
      <Show when={props.status.state === "unreachable"}>
        <Callout tone="destructive">
          <CircleAlertIcon />
          <StatusText
            title={t("Couldn't reach the classifier")}
            message={props.status.message}
            detail={t(
              "Check the URL and that alloy-ml is running. Uploads work without suggestions meanwhile.",
            )}
          />
        </Callout>
      </Show>
      <Show when={props.status.state === "unconfigured"}>
        <p class="text-foreground-dim text-xs">
          {t("Add the classifier URL above to start suggesting games.")}
        </p>
      </Show>
      <Show when={props.status.state === "disabled"}>
        <p class="text-foreground-dim text-xs">
          {t("Game suggestions are off. New uploads don't ask the classifier.")}
        </p>
      </Show>
    </>
  )
}

function readyDetail(status: GameIdentificationStatus): string {
  const info = status.modelInfo
  if (!info) return status.model
  const games = tp(info.classes, "{count} game", "{count} games")
  return info.trainedAt
    ? t("{model} · recognizes {games} · trained {date}", {
        model: status.model,
        games,
        date: formatCalendarDate(info.trainedAt),
      })
    : t("{model} · recognizes {games}", { model: status.model, games })
}

function StatusText(props: {
  title: JSX.Element
  detail: string
  message?: string | null
}) {
  return (
    <div class="flex min-w-0 flex-col gap-0.5">
      <p class="text-foreground font-medium break-words">{props.title}</p>
      <Show when={props.message}>
        {(message) => (
          <p class="text-foreground-muted text-2xs font-mono break-words">
            {message()}
          </p>
        )}
      </Show>
      <p class="text-foreground-muted text-xs break-words">{props.detail}</p>
    </div>
  )
}
