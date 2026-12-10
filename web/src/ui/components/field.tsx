import { t } from "@alloy/i18n"
import type { ComponentProps, JSX } from "@solidjs/web"
import { children, createMemo, For, omit, Show } from "solid-js"

import { messageFromUnknown } from "@/lib/contracts"
import { Label } from "@/ui/components/label"
import { cn } from "@/ui/lib/utils"

function FieldStateMarker(props: { children: JSX.Element }) {
  return (
    <span
      data-slot="field-state-marker"
      class="bg-surface-raised text-2xs text-foreground-muted inline-flex items-center rounded-full px-1.5 py-0.5 font-medium tracking-[0.06em] uppercase"
    >
      {props.children}
    </span>
  )
}

function FieldRequiredMarker() {
  return (
    <>
      <span
        aria-hidden="true"
        data-slot="field-required-marker"
        class="text-foreground-muted group-has-[:user-invalid]/field:text-destructive group-has-[[aria-invalid=true]]/field:text-destructive group-data-[invalid=true]/field:text-destructive font-semibold transition-colors"
      >
        {"*"}
      </span>
      <span class="sr-only">{t("required")}</span>
    </>
  )
}

function FieldHeaderContent(props: {
  children: JSX.Element
  optional?: boolean
  required?: boolean
}) {
  return (
    <>
      <span class="flex min-w-0 items-baseline gap-0.5">
        <span class="min-w-0">{props.children}</span>
        <Show when={props.required}>
          <FieldRequiredMarker />
        </Show>
      </span>
      <Show when={props.optional}>
        <FieldStateMarker>{t("Optional")}</FieldStateMarker>
      </Show>
    </>
  )
}

/**
 * Plain markup: label a control with `for`/`id` and mark the field invalid
 * with `data-invalid="true"`, as the legacy Field did.
 */
function Field(props: ComponentProps<"div">) {
  const rest = omit(props, "class")
  return (
    <div
      role="group"
      data-slot="field"
      class={cn(
        "group/field flex w-full flex-col gap-2 data-[invalid=true]:text-destructive [&>.sr-only]:w-auto",
        // Not a popup: a select's list renders in place, in the top layer, and
        // would stretch to the viewport.
        "[&>:where(:not([popover]))]:w-full",
        props.class,
      )}
      {...rest}
    />
  )
}

function FieldLabel(
  props: ComponentProps<typeof Label> & {
    required?: boolean
    optional?: boolean
  },
) {
  const rest = omit(props, "class", "children", "required", "optional")
  return (
    <Label
      data-slot="field-label"
      class={cn(
        "group/field-label peer/field-label flex w-fit items-center gap-2.5 leading-tight group-has-[:user-invalid]/field:text-destructive group-has-[[aria-invalid=true]]/field:text-destructive group-data-[disabled=true]/field:opacity-50 group-data-[invalid=true]/field:text-destructive has-data-checked:border-primary/30 has-data-checked:bg-primary/5 has-[>[data-slot=field]]:rounded-lg has-[>[data-slot=field]]:border has-[>[data-slot=field]]:border-border *:data-[slot=field]:p-3 dark:has-data-checked:border-primary/20 dark:has-data-checked:bg-primary/10",
        "has-[>[data-slot=field]]:w-full has-[>[data-slot=field]]:flex-col",
        props.class,
      )}
      {...rest}
    >
      <FieldHeaderContent required={props.required} optional={props.optional}>
        {props.children}
      </FieldHeaderContent>
    </Label>
  )
}

function FieldDescription(props: ComponentProps<"p">) {
  const rest = omit(props, "class")
  return (
    <p
      data-slot="field-description"
      class={cn(
        "text-left text-sm leading-relaxed font-normal text-foreground-muted group-has-data-horizontal/field:text-balance [[data-variant=legend]+&]:-mt-1.5",
        "last:mt-0 nth-last-2:-mt-1",
        "[&>a]:underline [&>a]:underline-offset-4 [&>a:hover]:text-primary",
        props.class,
      )}
      {...rest}
    />
  )
}

/**
 * Shows its children, or else the distinct messages of `errors` (anything
 * `messageFromUnknown` reads: strings, Errors, `{ message }`): one as text,
 * several as a list. Renders nothing when there is neither.
 */
function FieldError(
  props: ComponentProps<"div"> & {
    errors?: Array<unknown>
  },
) {
  const rest = omit(props, "class", "children", "errors")
  const content = children(() => props.children)
  const messages = createMemo(() => {
    const unique = new Set<string>()
    for (const error of props.errors ?? []) {
      const message = messageFromUnknown(error)
      if (message) unique.add(message)
    }
    return [...unique]
  })

  return (
    <Show when={content() || messages().length > 0}>
      <div
        role="alert"
        data-slot="field-error"
        class={cn(
          "text-sm leading-normal font-medium text-destructive",
          props.class,
        )}
        {...rest}
      >
        <Show when={!content()} fallback={content()}>
          <Show when={messages().length > 1} fallback={messages()[0]}>
            <ul class="ml-4 flex list-disc flex-col gap-1">
              <For each={messages()}>{(message) => <li>{message}</li>}</For>
            </ul>
          </Show>
        </Show>
      </div>
    </Show>
  )
}

export { Field, FieldDescription, FieldError, FieldLabel }
