import type { ComponentProps, JSX } from "@solidjs/web"
import { omit, Show } from "solid-js"

import {
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
} from "@/ui/components/input-group"
import { cn } from "@/ui/lib/utils"

type InputValue = ComponentProps<"input">["value"]

function characterCount(value: InputValue) {
  if (value == null || Array.isArray(value)) return 0
  return String(value).length
}

function LimitCounter(props: { current: number; max: number }) {
  return (
    <span
      class="text-foreground-muted text-xs font-semibold tabular-nums"
      aria-hidden="true"
    >
      {props.current}/{props.max}
    </span>
  )
}

function maxFromLength(maxlength: unknown) {
  const max = typeof maxlength === "string" ? Number(maxlength) : maxlength
  return typeof max === "number" && Number.isFinite(max) ? max : undefined
}

type LimitedInputProps = ComponentProps<typeof InputGroupInput> & {
  groupClass?: string
}

/**
 * A text input with a live `current/max` counter when it has a `maxlength`.
 * Controlled like any input: pass `value` and write it back from `onInput`.
 */
function LimitedInput(props: LimitedInputProps): JSX.Element {
  const rest = omit(props, "class", "groupClass", "maxlength", "value")
  const max = () => maxFromLength(props.maxlength)
  return (
    <InputGroup class={props.groupClass}>
      <InputGroupInput
        value={props.value}
        maxlength={props.maxlength}
        class={cn("px-3", max() !== undefined && "pr-0", props.class)}
        {...rest}
      />
      <Show when={max()}>
        {(limit) => (
          <InputGroupAddon align="inline-end" class="pointer-events-none pl-2">
            <LimitCounter current={characterCount(props.value)} max={limit()} />
          </InputGroupAddon>
        )}
      </Show>
    </InputGroup>
  )
}

export { LimitedInput }
