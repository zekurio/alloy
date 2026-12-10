import { createMemo, createSignal, type Accessor } from "solid-js"

type ActiveOption = {
  options: readonly unknown[]
  index: number
  navigated: boolean
}

/**
 * Highlighted option for a suggestion list. The highlight returns to the top
 * whenever the options change identity; `navigated` records whether the user
 * has moved it with the arrow keys since then.
 */
export function useActiveOption(options: Accessor<readonly unknown[]>) {
  const [state, setState] = createSignal<ActiveOption>({
    options: [],
    index: 0,
    navigated: false,
  })
  const current = createMemo<ActiveOption>(() => {
    const list = options()
    const value = state()
    return value.options === list
      ? value
      : { options: list, index: 0, navigated: false }
  })

  const move = (step: 1 | -1) => {
    const list = options()
    if (list.length === 0) return
    const index = current().index
    setState({
      options: list,
      index: (index + step + list.length) % list.length,
      navigated: true,
    })
  }

  const highlight = (index: number) => {
    setState({ options: options(), index, navigated: current().navigated })
  }

  return {
    activeIndex: () => current().index,
    navigated: () => current().navigated,
    move,
    highlight,
  }
}
