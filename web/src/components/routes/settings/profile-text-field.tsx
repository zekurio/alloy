import type { JSX } from "@solidjs/web"
import { Show } from "solid-js"

import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@/ui/components/field"
import { Input } from "@/ui/components/input"

/**
 * What the text field needs from its form field. `errors` are the errors to
 * show: undefined until the field was touched or a submit was tried, so a
 * fresh form doesn't open full of complaints.
 */
export type ProfileFieldController = {
  name: string
  value: string
  errors: string[] | undefined
  handleBlur: () => void
  handleChange: (value: string) => void
}

export function ProfileTextField(props: {
  autoComplete: string
  description?: JSX.Element
  /** The value is set elsewhere, such as by the sign-in provider. */
  disabled?: boolean
  field: ProfileFieldController
  isSubmitting: boolean
  label: string
  onChangeValue?: (value: string) => string
  placeholder?: string
  required?: boolean
}) {
  const invalid = () => (props.field.errors?.length ?? 0) > 0
  const hintId = () =>
    props.description ? `${props.field.name}-hint` : undefined

  return (
    <Field>
      <FieldLabel for={props.field.name} required={props.required ?? false}>
        {props.label}
      </FieldLabel>
      <Input
        id={props.field.name}
        type="text"
        autocomplete={props.autoComplete}
        data-1p-ignore="true"
        autocapitalize="none"
        autocorrect="off"
        spellcheck={false}
        value={props.field.value}
        placeholder={props.placeholder}
        onBlur={() => props.field.handleBlur()}
        onInput={(e) => {
          const raw = e.currentTarget.value
          props.field.handleChange(props.onChangeValue?.(raw) ?? raw)
        }}
        disabled={(props.disabled ?? false) || props.isSubmitting}
        aria-invalid={invalid() ? "true" : undefined}
        aria-describedby={invalid() ? `${props.field.name}-error` : hintId()}
      />
      <Show when={props.description}>
        <FieldDescription id={hintId()} class="text-foreground-dim text-xs">
          {props.description}
        </FieldDescription>
      </Show>
      <FieldError
        id={`${props.field.name}-error`}
        errors={props.field.errors}
      />
    </Field>
  )
}
