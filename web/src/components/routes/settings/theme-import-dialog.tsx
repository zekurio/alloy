import { t, tp } from "@alloy/i18n"
import { createSignal, For, Show } from "solid-js"

import { saveAccountTheme } from "@/lib/account-themes"
import { errorMessage } from "@/lib/error-message"
import { createForm } from "@/lib/form"
import { Button } from "@/ui/components/button"
import {
  ResponsiveDialog,
  ResponsiveDialogBody,
  ResponsiveDialogClose,
  ResponsiveDialogContent,
  ResponsiveDialogDescription,
  ResponsiveDialogFooter,
  ResponsiveDialogHeader,
  ResponsiveDialogTitle,
} from "@/ui/components/responsive-dialog"
import { Textarea } from "@/ui/components/textarea"
import { CircleAlertIcon, FileUpIcon, PlusIcon } from "@/ui/icons"
import { getThemeState, selectThemeFamily } from "@/ui/lib/theme"
import {
  importThemeSources,
  newCustomThemeId,
  uniqueThemeName,
  type ThemeSource,
} from "@/ui/lib/theme-custom"
import { toast } from "@/ui/lib/toast"
import { cn } from "@/ui/lib/utils"

const THEME_JSON_PLACEHOLDER = `{
  "version": 2,
  "name": "Aurora",
  "variants": [
    { "appearance": "light",
      "colors": { "background": "#f7f8fb", "accent": "#0369a1" } },
    { "name": "Midnight", "appearance": "dark",
      "colors": { "background": "#10131a", "accent": "#7dd3fc" } }
  ]
}`

type ImportResult = {
  added: string[]
  errors: string[]
}

/**
 * Adds themes from Alloy theme files, chosen as files or pasted as JSON.
 * Files are added as soon as they're picked; pasted JSON waits for the
 * button.
 */
export function ThemeImportDialog(props: {
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  return (
    <ResponsiveDialog open={props.open} onOpenChange={props.onOpenChange}>
      <ResponsiveDialogContent variant="secondary" class="sm:max-w-xl">
        {/* The popup unmounts on close, so each opening starts empty. */}
        <ThemeImportForm onDone={() => props.onOpenChange(false)} />
      </ResponsiveDialogContent>
    </ResponsiveDialog>
  )
}

/** Saves each readable theme to the account, stopping at the first failure. */
async function importThemes(
  sources: readonly ThemeSource[],
): Promise<ImportResult> {
  const result = importThemeSources(sources)
  if (result.themes.length === 0) {
    return { added: [], errors: result.errors }
  }

  const errors = [...result.errors]
  const names = getThemeState().customThemes.map((theme) => theme.name)
  const added: string[] = []
  for (const draft of result.themes) {
    const name = uniqueThemeName(draft.name, names)
    try {
      const saved = await saveAccountTheme({
        ...draft,
        id: newCustomThemeId(),
        name,
        guided: false,
      })
      names.push(saved.name)
      added.push(saved.id)
    } catch (cause) {
      // The rest would most likely fail the same way, at the theme limit
      // or while offline.
      errors.push(
        t("{file}: {error}", {
          file: name,
          error: errorMessage(cause, t("Couldn't save theme")),
        }),
      )
      break
    }
  }
  return { added, errors }
}

function ThemeImportForm(props: { onDone: () => void }) {
  const [dragging, setDragging] = createSignal(false)
  const [adding, setAdding] = createSignal(false)
  const [errors, setErrors] = createSignal<string[]>([])
  let fileInput: HTMLInputElement | undefined

  async function importSources(
    sources: readonly ThemeSource[],
  ): Promise<ImportResult> {
    setAdding(true)
    try {
      const result = await importThemes(sources)
      setErrors(result.errors)
      const [first] = result.added
      if (first) {
        selectThemeFamily(first)
        toast.success(
          tp(
            result.added.length,
            "Added {count} theme",
            "Added {count} themes",
          ),
        )
        if (result.errors.length === 0) props.onDone()
      }
      return result
    } finally {
      setAdding(false)
    }
  }

  const form = createForm({
    defaultValues: { text: "" },
    onSubmit: async (values, formApi) => {
      if (!values.text.trim() || adding()) return
      const { added } = await importSources([{ text: values.text, name: null }])
      if (added.length > 0) formApi.reset()
    },
  })

  async function addFiles(files: FileList | null) {
    if (!files || files.length === 0) return
    const sources = await Promise.all(
      Array.from(files, async (file) => ({
        text: await file.text(),
        name: file.name,
      })),
    )
    void importSources(sources)
  }

  function drop(event: DragEvent) {
    event.preventDefault()
    setDragging(false)
    void addFiles(event.dataTransfer?.files ?? null)
  }

  return (
    <form
      onSubmit={(event) => {
        event.stopPropagation()
        void form.handleSubmit(event)
      }}
    >
      <ResponsiveDialogHeader>
        <ResponsiveDialogTitle>{t("Add a theme")}</ResponsiveDialogTitle>
        <ResponsiveDialogDescription>
          {t("Import Alloy theme files into your account.")}
        </ResponsiveDialogDescription>
      </ResponsiveDialogHeader>
      <ResponsiveDialogBody class="flex flex-col gap-4">
        <div
          onDragOver={(event) => {
            event.preventDefault()
            setDragging(true)
          }}
          onDragLeave={() => setDragging(false)}
          onDrop={drop}
          class={cn(
            "flex items-center gap-3 rounded-lg border border-dashed p-3 transition-colors",
            dragging() ? "border-accent bg-accent-soft" : "border-border",
          )}
        >
          <div class="min-w-0 flex-1">
            <p class="text-sm font-medium">{t("Theme files")}</p>
            <p class="text-foreground-dim text-xs">
              {t("Drop Alloy theme .json files here.")}
            </p>
          </div>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={adding()}
            onClick={() => fileInput?.click()}
          >
            <FileUpIcon />
            {t("Choose files")}
          </Button>
          <input
            ref={(element) => (fileInput = element)}
            type="file"
            accept=".json,application/json"
            multiple
            hidden
            onChange={(event) => {
              void addFiles(event.currentTarget.files)
              event.currentTarget.value = ""
            }}
          />
        </div>

        <div class="flex flex-col gap-1.5">
          <label for="theme-import-json" class="text-sm font-medium">
            {t("Theme JSON")}
          </label>
          <Textarea
            id="theme-import-json"
            value={form.values.text}
            spellcheck={false}
            placeholder={THEME_JSON_PLACEHOLDER}
            class="min-h-48 font-mono text-xs"
            onInput={(event) =>
              form.setValue("text", event.currentTarget.value)
            }
          />
          <p class="text-foreground-dim text-xs">
            {t(
              "Colors you leave out are derived from the background and accent.",
            )}
          </p>
        </div>

        <Show when={errors().length > 0}>
          <ul role="alert" class="text-destructive flex flex-col gap-1 text-sm">
            <For each={errors()}>
              {(error) => (
                <li class="flex items-start gap-2">
                  <CircleAlertIcon class="mt-0.5 size-4 shrink-0" />
                  <span class="min-w-0 break-words">{error}</span>
                </li>
              )}
            </For>
          </ul>
        </Show>
      </ResponsiveDialogBody>
      <ResponsiveDialogFooter>
        <ResponsiveDialogClose
          render={(closeProps) => (
            <Button {...closeProps} type="button" variant="ghost" />
          )}
        >
          {t("Cancel")}
        </ResponsiveDialogClose>
        <Button
          type="submit"
          variant="primary"
          disabled={!form.values.text.trim() || adding()}
        >
          <PlusIcon />
          {t("Add theme")}
        </Button>
      </ResponsiveDialogFooter>
    </form>
  )
}
