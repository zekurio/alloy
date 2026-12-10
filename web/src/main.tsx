import { render } from "@solidjs/web"
import { Toggle } from "@ui-sdk/solid/toggle"
import { createSignal } from "solid-js"

function App() {
  const [count, setCount] = createSignal(0)
  return (
    <div>
      <button onClick={() => setCount((c) => c + 1)}>count {count()}</button>
      <Toggle>Bookmark</Toggle>
    </div>
  )
}

const root = document.getElementById("root")
if (!root) throw new Error("Missing root element")
render(() => <App />, root)
