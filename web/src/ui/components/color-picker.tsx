import { t } from "@alloy/i18n"
import {
  ColorPicker as ColorPickerPrimitive,
  ColorPickerArea,
  ColorPickerAreaThumb,
  ColorPickerInput,
  ColorPickerSlider,
  ColorPickerSliderThumb,
} from "@ui-sdk/solid/color-picker"
import { Show } from "solid-js"

import { ColorSwatch } from "@/ui/components/color-swatch"
import { Input } from "@/ui/components/input"
import {
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@/ui/components/popover"
import { hueColor, parseCssColor, rgbaToHsva } from "@/ui/lib/color"
import { cn } from "@/ui/lib/utils"

const THUMB_CLASS_NAME =
  "pointer-events-auto size-3.5 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white bg-(--color-picker-color) shadow-[0_0_0_1px_oklch(0_0_0/0.5)] outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"

// The full-strength rainbow the legacy rail drew. UI SDK's own
// `--color-slider-background` runs the hue at the colour's current saturation
// and brightness, which dulls the rail for muted colours.
const HUE_RAIL_BACKGROUND =
  "linear-gradient(to right, #ff0000, #ffff00, #00ff00, #00ffff, #0000ff, #ff00ff, #ff0000)"

/** `#rrggbbaa` from a translucent input colour, cut to the opaque `#rrggbb`. */
function opaqueHex(value: string): string {
  return /^#[0-9a-f]{8}$/i.test(value) ? value.slice(0, 7) : value
}

/**
 * The hue rail's thumb shows the pure hue, as the legacy picker did. A grey
 * has no hue to show, so it keeps the colour itself.
 */
function hueThumbColor(value: string): string | undefined {
  const rgba = parseCssColor(value)
  if (!rgba) return undefined
  const hsva = rgbaToHsva(rgba)
  return hsva.s === 0 ? undefined : hueColor(hsva.h)
}

/**
 * Colour picker: a saturation/brightness area, a hue rail, and a swatch
 * trigger, on UI SDK's Color Picker. Used instead of `<input type="color">`,
 * whose native dialog looks different in every browser and can't match the
 * app's styling. It reads any CSS colour and emits `#rrggbb`. UI SDK keeps
 * the hue while the colour passes through grey, so the hue rail never goes
 * inert at saturation 0.
 */
export function ColorPicker(props: {
  /** Any CSS colour. Unparseable values open the picker on black. */
  value: string
  onValueChange: (next: string) => void
  label: string
  /** Adds a `#rrggbb` field, for when the swatch has no text field beside it. */
  hexInput?: boolean
  disabled?: boolean
  class?: string
}) {
  return (
    <ColorPickerPrimitive
      value={props.value}
      onValueChange={(next) => props.onValueChange(opaqueHex(next))}
      space="hsv"
      format="hex"
      disabled={props.disabled}
      aria-label={props.label}
      // The trigger sits in its caller's layout like the legacy button did.
      class="contents"
    >
      <Popover>
        <PopoverTrigger
          disabled={props.disabled}
          aria-label={t("Pick a color for {label}", { label: props.label })}
          class={cn(
            "border-border hover:border-border-strong focus-visible:ring-ring focus-visible:ring-offset-background size-9 shrink-0 rounded-md border p-0.5 transition-colors focus-visible:ring-2 focus-visible:ring-offset-2 focus-visible:outline-none disabled:pointer-events-none disabled:opacity-40 sm:size-8",
            props.class,
          )}
        >
          <ColorSwatch color={props.value} class="rounded-sm border-0" />
        </PopoverTrigger>
        <PopoverContent align="end" class="w-60 gap-3">
          <ColorPickerArea
            class="relative h-32 w-full shrink-0 cursor-crosshair touch-none rounded-md"
            style={{ background: "var(--color-area-background)" }}
          >
            <ColorPickerAreaThumb
              aria-label={t("{label} saturation and brightness", {
                label: props.label,
              })}
              class={THUMB_CLASS_NAME}
            />
          </ColorPickerArea>
          <ColorPickerSlider
            channel="hue"
            class="relative h-3 w-full shrink-0 cursor-pointer touch-none rounded-full"
            style={{ background: HUE_RAIL_BACKGROUND }}
          >
            <ColorPickerSliderThumb
              aria-label={t("{label} hue", { label: props.label })}
              class={cn(THUMB_CLASS_NAME, "top-1/2")}
              style={{ background: hueThumbColor(props.value) }}
            />
          </ColorPickerSlider>
          <Show when={props.hexInput}>
            {/* Reads the typed colour on Enter or when the field loses focus;
                text that isn't a colour goes back to the current one. */}
            <ColorPickerInput
              aria-label={t("{label} hex value", { label: props.label })}
              spellcheck={false}
              render={(inputProps) => (
                <Input {...inputProps} class="font-mono text-xs" />
              )}
            />
          </Show>
        </PopoverContent>
      </Popover>
    </ColorPickerPrimitive>
  )
}
