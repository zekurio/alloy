import { cx, type ClassValue } from "@/ui/lib/utils"

/**
 * A small `class-variance-authority`: a base class plus one class per chosen
 * variant, `defaultVariants` for unset ones, and `compoundVariants` for
 * combinations. Like cva it only joins classes; wrap the result in `cn` to
 * resolve conflicts with a caller's class.
 */

type VariantSchema = {
  [variant: string]: { [value: string]: ClassValue }
}

/** `"true" | "false"` keys select with booleans, as in cva. */
type VariantKey<Key> = Key extends "true" | "false" ? boolean : Key

type VariantSelection<Schema extends VariantSchema> = {
  [Variant in keyof Schema]?: VariantKey<keyof Schema[Variant]> | null
}

interface ClassProps {
  class?: ClassValue
  className?: ClassValue
}

type CompoundVariant<Schema extends VariantSchema> = {
  [Variant in keyof Schema]?:
    | VariantKey<keyof Schema[Variant]>
    | readonly VariantKey<keyof Schema[Variant]>[]
} & ClassProps

interface VariantConfig<Schema extends VariantSchema> {
  variants?: Schema
  defaultVariants?: VariantSelection<Schema>
  compoundVariants?: readonly CompoundVariant<Schema>[]
}

export type VariantFunction<Schema extends VariantSchema> = (
  props?: VariantSelection<Schema> & ClassProps,
) => string

/**
 * The variant props a `cva` function takes, without `class`. Built from the
 * inferred schema, not `Omit<Parameters<Fn>[0]>`: Omit over a mapped type
 * keeps the schema's string index signature, which then collides with every
 * prop of an interface extending it.
 */
export type VariantProps<Fn> =
  Fn extends VariantFunction<infer Schema>
    ? { [Variant in keyof Schema & string]?: VariantSelection<Schema>[Variant] }
    : never

export function cva<Schema extends VariantSchema>(
  base: ClassValue,
  config: VariantConfig<Schema> = {},
): VariantFunction<Schema> {
  const variants = config.variants
  return (props) => {
    if (!variants) return cx(base, props?.class, props?.className)

    const chosen = new Map<string, string>()
    const classes: ClassValue[] = [base]
    for (const [variant, options] of Object.entries(variants)) {
      const selected = props?.[variant]
      // null opts out of the variant, default included.
      if (selected === null) continue
      const key =
        keyOf(selected) ?? keyOf(config.defaultVariants?.[variant] ?? undefined)
      if (key === undefined) continue
      chosen.set(variant, key)
      classes.push(options[key])
    }

    for (const compound of config.compoundVariants ?? []) {
      const matches = Object.entries(compound).every(([variant, expected]) => {
        if (variant === "class" || variant === "className") return true
        const value = chosen.get(variant)
        if (value === undefined) return false
        return Array.isArray(expected)
          ? expected.some((entry) => keyOf(entry) === value)
          : keyOf(expected) === value
      })
      if (matches) classes.push(compound.class, compound.className)
    }

    classes.push(props?.class, props?.className)
    return cx(classes)
  }
}

function keyOf(value: unknown): string | undefined {
  if (typeof value === "string") return value
  if (typeof value === "boolean" || typeof value === "number") {
    return String(value)
  }
  return undefined
}
