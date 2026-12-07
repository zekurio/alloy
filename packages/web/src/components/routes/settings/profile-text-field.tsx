import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@alloy/ui/components/field"
import { Input } from "@alloy/ui/components/input"
import type { ReactNode } from "react"

import { fieldErrorState } from "@/components/routes/field-error-state"

type ProfileFieldController = {
  name: string
  state: {
    value: string
    meta: {
      errors: Array<unknown>
      isTouched: boolean
      isValid: boolean
    }
  }
  handleBlur: () => void
  handleChange: (value: string) => void
}

export function ProfileTextField({
  autoComplete,
  description,
  disabled = false,
  field,
  isSubmitting,
  label,
  onChangeValue,
  placeholder,
  required = false,
  submissionAttempts,
}: {
  autoComplete: string
  description?: ReactNode
  /** The value is set elsewhere, such as by the sign-in provider. */
  disabled?: boolean
  field: ProfileFieldController
  isSubmitting: boolean
  label: string
  onChangeValue?: (value: string) => string
  placeholder?: string
  required?: boolean
  submissionAttempts: number
}) {
  const { errors, invalid } = fieldErrorState(
    field.state.meta,
    submissionAttempts,
  )
  const hintId = description ? `${field.name}-hint` : undefined

  return (
    <Field>
      <FieldLabel htmlFor={field.name} required={required}>
        {label}
      </FieldLabel>
      <Input
        id={field.name}
        type="text"
        autoComplete={autoComplete}
        data-1p-ignore="true"
        autoCapitalize="none"
        autoCorrect="off"
        spellCheck={false}
        value={field.state.value}
        placeholder={placeholder}
        onBlur={field.handleBlur}
        onChange={(e) =>
          field.handleChange(onChangeValue?.(e.target.value) ?? e.target.value)
        }
        disabled={disabled || isSubmitting}
        aria-invalid={invalid || undefined}
        aria-describedby={invalid ? `${field.name}-error` : hintId}
      />
      {description ? (
        <FieldDescription id={hintId} className="text-foreground-dim text-xs">
          {description}
        </FieldDescription>
      ) : null}
      <FieldError id={`${field.name}-error`} errors={errors} />
    </Field>
  )
}
