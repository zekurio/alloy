import { t } from "@alloy/i18n"
import type { JSX } from "@solidjs/web"
import {
  action,
  createMemo,
  createOptimistic,
  createSignal,
  onSettled,
  Show,
} from "solid-js"

import { api } from "@/api/client"
import type { UpdateAdminGameRequest } from "@/api/schema.gen"
import { errorMessage } from "@/lib/error-message"
import { createForm } from "@/lib/form"
import { createObjectUrl, revokeObjectUrl } from "@/lib/object-url"
import { retryRateLimited } from "@/lib/retry-rate-limited"
import { Button } from "@/ui/components/button"
import { DatePicker } from "@/ui/components/date-picker"
import { Field, FieldError, FieldLabel } from "@/ui/components/field"
import { Input } from "@/ui/components/input"
import {
  ResponsiveDialog,
  ResponsiveDialogBody,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
  ResponsiveDialogTrigger,
} from "@/ui/components/responsive-dialog"
import { PencilIcon, PlusIcon } from "@/ui/icons"
import { cn } from "@/ui/lib/utils"

import { AdminDialogFooter } from "./admin-dialog-footer"
import {
  dateInputValue,
  GAME_ASSET_ROLES,
  GAME_ASSET_URL,
  invalidateAdminGames,
  markAdminGameCreated,
  releaseDatePayload,
  type AdminGameRow,
  type GameAssetRole,
} from "./admin-game-data"
import { GameArtworkEditor } from "./game-artwork-editor"
import { SteamGridDBArtworkGrid } from "./steamgriddb-artwork-grid"

const PREVIEW_LABEL = "game artwork preview"

/**
 * An artwork change waiting for the dialog's save. Nothing reaches the server
 * until then, so cancelling the dialog discards every slot at once. A staged
 * file carries the blob URL its tile previews, revoked when the file leaves.
 */
type StagedArtwork =
  | { kind: "file"; file: File; preview: string | null }
  | { kind: "url"; url: string; preview: string }
  | { kind: "remove" }

type StagedArtworkMap = Partial<Record<GameAssetRole, StagedArtwork>>

type GameDetailValues = {
  name: string
  releaseDate: string
}

type EditGameValues = GameDetailValues & { slug: string }

function stagedFile(file: File): StagedArtwork {
  return { kind: "file", file, preview: createObjectUrl(file, PREVIEW_LABEL) }
}

function releasePreview(change: StagedArtwork | undefined) {
  if (change?.kind === "file") revokeObjectUrl(change.preview, PREVIEW_LABEL)
}

/** Swaps one staged slot, revoking the replaced file's preview URL. */
function restage(
  staged: StagedArtworkMap,
  role: GameAssetRole,
  change: StagedArtwork | null,
) {
  if (staged[role] !== change) releasePreview(staged[role])
  const next = { ...staged }
  if (change) next[role] = change
  else delete next[role]
  return next
}

/**
 * The staged artwork of one open dialog. Change it from event handlers only:
 * staging revokes the preview it replaces. The previews still staged are
 * revoked when the dialog content unmounts.
 */
function createStagedArtwork() {
  // A plain copy for the handlers and the cleanup, which must not wait for
  // the signal's next flush.
  let current: StagedArtworkMap = {}
  const [staged, setStaged] = createSignal<StagedArtworkMap>({})
  const replace = (next: StagedArtworkMap) => {
    current = next
    setStaged(next)
  }

  onSettled(() => () => {
    for (const change of Object.values(current)) releasePreview(change)
  })

  return {
    /** Reactive: read in JSX and memos. */
    staged,
    /** The latest map, for event handlers. */
    current: () => current,
    stage: (role: GameAssetRole, change: StagedArtwork | null) =>
      replace(restage(current, role, change)),
    /** Replaces the whole map without revoking anything. */
    replace,
  }
}

export function CreateGameDialog() {
  const [open, setOpen] = createSignal(false)

  return (
    <ResponsiveDialog open={open()} onOpenChange={setOpen}>
      <ResponsiveDialogTrigger
        render={(triggerProps) => (
          <Button
            {...triggerProps}
            type="button"
            variant="secondary"
            size="icon"
            aria-label={t("Add game")}
          >
            <PlusIcon />
          </Button>
        )}
      />
      <ResponsiveDialogContent class="md:max-w-[640px]">
        <CreateGameForm onCreated={() => setOpen(false)} />
      </ResponsiveDialogContent>
    </ResponsiveDialog>
  )
}

/** Lives inside the dialog content, so each open starts from a blank draft. */
function CreateGameForm(props: { onCreated: () => void }) {
  const [role, setRole] = createSignal<GameAssetRole>("grid")
  const artwork = createStagedArtwork()
  // The action holds the form's settled state until the games list has
  // refetched; this flag keeps "Creating…" on screen through that hold and
  // reverts on its own once the transition lands.
  const [creating, setCreating] = createOptimistic(false)
  const createGame = action(async function* (body: FormData) {
    setCreating(true)
    const created = await retryRateLimited(() => api.createAdminGame({ body }))
    yield
    markAdminGameCreated(created.id)
    invalidateAdminGames()
    return created
  })
  const form = createForm<GameDetailValues>({
    defaultValues: { name: "", releaseDate: "" },
    onSubmit: async (values) => {
      const trimmed = values.name.trim()
      if (!trimmed) return
      // One multipart request, so a game never exists without the artwork
      // picked for it.
      const body = new FormData()
      body.append("name", trimmed)
      const releaseDate = releaseDatePayload(values.releaseDate)
      if (releaseDate) body.append("releaseDate", releaseDate)
      for (const item of GAME_ASSET_ROLES) {
        const change = artwork.current()[item]
        if (change?.kind === "file") body.append(item, change.file)
      }
      await createGame(body)
      props.onCreated()
    },
  })
  const saving = () => creating() || form.isSubmitting()
  const submitError = () => {
    const cause = form.submitError()
    return cause ? errorMessage(cause, t("Couldn't create game")) : null
  }

  return (
    <form onSubmit={form.handleSubmit}>
      <ResponsiveDialogHeader>
        <ResponsiveDialogTitle>{t("New custom game")}</ResponsiveDialogTitle>
      </ResponsiveDialogHeader>
      <GameEditorBody error={submitError()}>
        <GameDetailFields
          idPrefix="new-game"
          name={form.values.name}
          onNameChange={(name) => form.setValue("name", name)}
          releaseDate={form.values.releaseDate}
          onReleaseDateChange={(date) => form.setValue("releaseDate", date)}
        />
        <GameArtworkEditor
          role={role()}
          onRoleChange={setRole}
          src={(item) => {
            const change = artwork.staged()[item]
            return change && change.kind !== "remove" ? change.preview : null
          }}
          // Everything in a new game is unsaved, so the marker says nothing.
          changed={() => false}
          disabled={saving()}
          onFile={(item, file) => artwork.stage(item, stagedFile(file))}
          onRemove={(item) => artwork.stage(item, null)}
        />
      </GameEditorBody>
      <AdminDialogFooter
        pending={saving()}
        failed={Boolean(submitError())}
        disabled={form.values.name.trim().length === 0}
        pendingLabel={t("Creating…")}
      >
        {t("Create")}
      </AdminDialogFooter>
    </form>
  )
}

export function EditGameDialog(props: { game: AdminGameRow }) {
  const [open, setOpen] = createSignal(false)

  return (
    <ResponsiveDialog open={open()} onOpenChange={setOpen}>
      <ResponsiveDialogTrigger
        render={(triggerProps) => (
          <Button
            {...triggerProps}
            type="button"
            variant="ghost"
            size="icon"
            aria-label={t("Edit game")}
          >
            <PencilIcon class="size-3.5" />
          </Button>
        )}
      />
      <ResponsiveDialogContent class="md:max-w-[640px]">
        <EditGameDraft game={props.game} onSaved={() => setOpen(false)} />
      </ResponsiveDialogContent>
    </ResponsiveDialog>
  )
}

/**
 * Seeds the form from the game when the dialog opens, and does not reseed
 * when the row changes: the draft must keep diffing against what is saved.
 * Mounted with the dialog content, so each open takes a fresh seed.
 */
function EditGameDraft(props: { game: AdminGameRow; onSaved: () => void }) {
  // Never recomputes on purpose: the seed is what the game was at opening.
  const seed = createMemo(
    (): EditGameValues => ({
      name: props.game.name,
      slug: props.game.slug,
      releaseDate: dateInputValue(props.game.releaseDate),
    }),
    { equals: () => true },
  )

  return (
    <Show when={seed()} keyed>
      {(initial) => (
        <EditGameForm
          initial={initial}
          game={props.game}
          onSaved={props.onSaved}
        />
      )}
    </Show>
  )
}

/**
 * Each step of a save keeps the row the server answered with, so a failure
 * partway diffs against the steps that went through.
 */
function EditGameForm(props: {
  /** Fixed for this form. */
  initial: EditGameValues
  game: AdminGameRow
  onSaved: () => void
}) {
  const [savedGame, setSavedGame] = createSignal<AdminGameRow | null>(null)
  const game = () => savedGame() ?? props.game
  const [role, setRole] = createSignal<GameAssetRole>("grid")
  const artwork = createStagedArtwork()

  const form = createForm<EditGameValues>({
    defaultValues: props.initial,
    onSubmit: async () => {
      if (!complete() || !dirty()) return
      const gameId = game().id
      const staged = artwork.current()
      // Details, SteamGridDB picks and removals share one request; only
      // uploads need their own. Each step clears what it saved, so a failure
      // partway leaves exactly the unsaved changes staged for a retry. Not an
      // `action` for that reason: an action holds its writes until it
      // settles, and a failed step would take the earlier ones with it.
      const patch: UpdateAdminGameRequest = { ...details() }
      const uploads: StagedArtworkMap = {}
      for (const item of GAME_ASSET_ROLES) {
        const change = staged[item]
        if (!change) continue
        if (change.kind === "file") uploads[item] = change
        else
          patch[GAME_ASSET_URL[item]] =
            change.kind === "url" ? change.url : null
      }
      try {
        if (Object.keys(patch).length > 0) {
          setSavedGame(
            await retryRateLimited(() =>
              api.updateAdminGame({ path: { gameId }, body: patch }),
            ),
          )
          artwork.replace(uploads)
        }
        for (const item of GAME_ASSET_ROLES) {
          const upload = uploads[item]
          if (upload?.kind !== "file") continue
          setSavedGame(
            await retryRateLimited(() =>
              api.replaceAdminGameAsset({
                path: { gameId, role: item },
                body: upload.file,
              }),
            ),
          )
          artwork.stage(item, null)
        }
      } finally {
        invalidateAdminGames()
      }
      props.onSaved()
    },
  })

  // Only what differs is sent: any write marks the game as customized, which
  // ends its automatic SteamGridDB refreshes.
  const details = createMemo(() => {
    const current = game()
    const changes: UpdateAdminGameRequest = {}
    const trimmedName = form.values.name.trim()
    const trimmedSlug = form.values.slug.trim()
    if (trimmedName !== current.name) changes.name = trimmedName
    if (trimmedSlug !== current.slug) changes.slug = trimmedSlug
    if (form.values.releaseDate !== dateInputValue(current.releaseDate)) {
      changes.releaseDate = releaseDatePayload(form.values.releaseDate)
    }
    return changes
  })
  const dirty = () =>
    Object.keys(details()).length > 0 ||
    Object.keys(artwork.staged()).length > 0
  const complete = () =>
    form.values.name.trim().length > 0 && form.values.slug.trim().length > 0

  const saving = () => form.isSubmitting()
  const saveError = () => {
    const cause = form.submitError()
    return cause ? errorMessage(cause, t("Couldn't save changes")) : null
  }

  const liveUrl = (item: GameAssetRole) => game()[GAME_ASSET_URL[item]]

  const slotSrc = (item: GameAssetRole) => {
    const change = artwork.staged()[item]
    if (!change) return liveUrl(item)
    return change.kind === "remove" ? null : change.preview
  }

  // What the selected slot would hold once saved, if it is a remote image.
  const selectedUrl = () => {
    const change = artwork.staged()[role()]
    if (!change) return liveUrl(role())
    return change.kind === "url" ? change.url : null
  }

  return (
    <form onSubmit={form.handleSubmit}>
      <ResponsiveDialogHeader>
        <ResponsiveDialogTitle>{t("Edit game")}</ResponsiveDialogTitle>
        <Show when={game().source === "steamgriddb"}>
          <ResponsiveDialogDescription>
            {t(
              "Customizations stop automatic SteamGridDB updates for this game.",
            )}
          </ResponsiveDialogDescription>
        </Show>
      </ResponsiveDialogHeader>
      <GameEditorBody error={saveError()}>
        <GameDetailFields
          idPrefix={`game-${props.game.id}`}
          name={form.values.name}
          onNameChange={(name) => form.setValue("name", name)}
          slug={form.values.slug}
          onSlugChange={(slug) => form.setValue("slug", slug)}
          releaseDate={form.values.releaseDate}
          onReleaseDateChange={(date) => form.setValue("releaseDate", date)}
        />
        <GameArtworkEditor
          role={role()}
          onRoleChange={setRole}
          src={slotSrc}
          changed={(item) => artwork.staged()[item] !== undefined}
          disabled={saving()}
          onFile={(item, file) => artwork.stage(item, stagedFile(file))}
          onRemove={(item) =>
            // With nothing saved in the slot, removing only undoes the staged
            // pick.
            artwork.stage(item, liveUrl(item) ? { kind: "remove" } : null)
          }
        >
          <Show when={game().steamgriddbId !== null}>
            <SteamGridDBArtworkGrid
              gameId={props.game.id}
              role={role()}
              selectedUrl={selectedUrl()}
              disabled={saving()}
              onPick={(asset) =>
                artwork.stage(
                  role(),
                  // Picking what is already saved undoes the staged change
                  // instead of rewriting it.
                  asset.url === liveUrl(role())
                    ? null
                    : {
                        kind: "url",
                        url: asset.url,
                        preview: asset.thumb ?? asset.url,
                      },
                )
              }
            />
          </Show>
        </GameArtworkEditor>
      </GameEditorBody>
      <AdminDialogFooter
        pending={saving()}
        failed={Boolean(saveError())}
        disabled={!complete() || !dirty()}
        pendingLabel={t("Saving…")}
      >
        {t("Save")}
      </AdminDialogFooter>
    </form>
  )
}

/**
 * The scrolling part of both game dialogs. The error sits below the scroll
 * area, next to the button that caused it, so a long artwork list can't push
 * it out of view.
 */
function GameEditorBody(props: {
  error: string | null
  children: JSX.Element
}) {
  return (
    <>
      <ResponsiveDialogBody class="flex flex-col gap-4 md:my-3 md:max-h-[70vh] md:overflow-y-auto md:py-1">
        {props.children}
      </ResponsiveDialogBody>
      <Show when={props.error}>
        <FieldError class="px-4 pb-3 md:px-6">{props.error}</FieldError>
      </Show>
    </>
  )
}

function GameDetailFields(props: {
  idPrefix: string
  name: string
  onNameChange: (value: string) => void
  /** Only existing games have a slug to edit; new ones get theirs derived. */
  slug?: string
  onSlugChange?: (value: string) => void
  releaseDate: string
  onReleaseDateChange: (value: string) => void
}) {
  const hasSlug = () => props.slug !== undefined
  return (
    <div class="grid grid-cols-2 gap-3 md:grid-cols-[1.4fr_1fr_1fr]">
      <Field class={cn("col-span-2", hasSlug() && "md:col-span-1")}>
        <FieldLabel for={`${props.idPrefix}-name`}>{t("Name")}</FieldLabel>
        <Input
          id={`${props.idPrefix}-name`}
          value={props.name}
          onInput={(event) => props.onNameChange(event.currentTarget.value)}
          maxlength={120}
          required
        />
      </Field>
      <Show when={hasSlug()}>
        <Field>
          <FieldLabel for={`${props.idPrefix}-slug`}>{t("Slug")}</FieldLabel>
          <Input
            id={`${props.idPrefix}-slug`}
            value={props.slug}
            onInput={(event) => props.onSlugChange?.(event.currentTarget.value)}
            maxlength={64}
            required
            autocapitalize="none"
            spellcheck={false}
          />
        </Field>
      </Show>
      <Field class={cn(!hasSlug() && "col-span-2 md:col-span-1")}>
        <FieldLabel for={`${props.idPrefix}-release`}>
          {t("Release date")}
        </FieldLabel>
        <DatePicker
          id={`${props.idPrefix}-release`}
          value={props.releaseDate}
          onValueChange={props.onReleaseDateChange}
        />
      </Field>
    </div>
  )
}
