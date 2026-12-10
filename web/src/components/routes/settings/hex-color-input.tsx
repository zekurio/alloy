import { createSignal } from "solid-js"

import { ColorPicker } from "@/ui/components/color-picker"
import { Input } from "@/ui/components/input"
import { cn } from "@/ui/lib/utils"

const HEX_COLOR_RE = /^#[0-9a-f]{6}$/i

/**
 * A `#rrggbb` text field beside a color picker. Typing reports only complete
 * colors. Leaving the field keeps what `commit` turns into a color and
 * otherwise restores `value`.
 */
export function HexColorInput(props: {
  id: string
  value: string
  /** Names the color for the picker. */
  label: string
  class?: string
  commit: (draft: string) => string | null
  onChange: (color: string) => void
}) {
  // A new value from outside (a picker, a reset) replaces whatever is typed.
  const [draft, setDraft] = createSignal(() => props.value)

  function updateDraft(next: string) {
    setDraft(next)
    const color = next.trim()
    if (HEX_COLOR_RE.test(color)) props.onChange(color)
  }

  function commitDraft(input: HTMLInputElement) {
    const color = props.commit(draft())
    if (color) props.onChange(color)
    const next = color ?? props.value
    // An unchanged draft would not rewrite the field.
    input.value = next
    setDraft(next)
  }

  return (
    <div class="flex items-center gap-2">
      <Input
        id={props.id}
        value={draft()}
        spellcheck={false}
        class={cn("min-w-0 flex-1 font-mono", props.class)}
        onInput={(event) => updateDraft(event.currentTarget.value)}
        onBlur={(event) => commitDraft(event.currentTarget)}
      />
      <ColorPicker
        value={props.value}
        label={props.label}
        onValueChange={updateDraft}
      />
    </div>
  )
}
