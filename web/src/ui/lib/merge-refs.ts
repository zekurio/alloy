/**
 * A Solid ref: a callback, or a list of them (`ref={[a, b]}`). The bare
 * element form only exists in types; the compiler turns `ref={el}` into a
 * callback before a component sees it.
 */
export type RefValue<T> =
  | T
  | ((node: T) => void)
  | readonly RefValue<T>[]
  | null
  | undefined

/**
 * One ref callback that hands the node to every given ref. Solid refs are
 * callbacks (a `let` variable ref is compiled into one), so this only has to
 * flatten lists and skip the empty slots.
 */
export function mergeRefs<T>(
  ...refs: readonly RefValue<T>[]
): (node: T) => void {
  return (node) => {
    for (const ref of refs) assignRef(ref, node)
  }
}

function assignRef<T>(ref: RefValue<T>, node: T): void {
  if (!ref) return
  if (Array.isArray(ref)) {
    for (const entry of ref) assignRef(entry, node)
    return
  }
  if (isRefCallback(ref)) ref(node)
}

// T itself may be a function type, so `typeof ref === "function"` can't
// narrow RefValue<T> to the callback on its own.
function isRefCallback<T>(ref: RefValue<T>): ref is (node: T) => void {
  return typeof ref === "function"
}
