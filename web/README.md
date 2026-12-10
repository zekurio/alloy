# Alloy web app

The web client: SolidJS 2, `@solidjs/router`, UI SDK (`@ui-sdk/solid`) for
component behaviour, Tailwind 4, built with Vite. It talks to the server
through `/api/v1` only (`api/openapi.yaml`), and its build output is served
by the server as described in `api/web-serving.md`.

## Commands

Run from the repository root, inside the Nix dev shell (`nix develop`):

```sh
pnpm --filter @alloy/web-solid dev        # http://localhost:5174, proxies /api
pnpm --filter @alloy/web-solid build      # writes web/dist
pnpm --filter @alloy/web-solid typecheck
pnpm --filter @alloy/web-solid gen:api    # after api/openapi.yaml changes
pnpm verify                               # format, lint, typecheck; must pass
```

The dev server proxies `/api` to `VITE_SERVER_URL` (default
`http://localhost:2552`). The server must trust the dev origin: add
`http://localhost:5174` to `TRUSTED_ORIGINS`.

## Dependencies

Every runtime dependency needs a reason. The whole list:

| Package                         | Why                                               |
| ------------------------------- | ------------------------------------------------- |
| `solid-js`, `@solidjs/web`      | The framework and its DOM renderer.               |
| `@solidjs/router`               | Routing, link handling, the `query` read cache.   |
| `@ui-sdk/core`, `@ui-sdk/solid` | Behaviour and accessibility of interactive parts. |
| `@alloy/i18n`                   | Message catalogs and `t()` (workspace, no deps).  |

Icons, toasts' look, BlurHash decoding, class-name merging, forms and the
API client are owned code in `src/`. Do not add a package for something a
short module can do; if a new dependency seems necessary, say why in the PR.

## Layout

```
src/main.tsx          boot: locale, theme, render
src/router.tsx        the route table (one `createRouter`)
src/routes/           one module per route, lazy-loaded
src/components/       feature components, grouped by feature
src/lib/              non-visual logic: queries, state, formatting
src/api/              typed client; schema.gen.ts is generated
src/ui/components/    design-system components (styled UI SDK parts)
src/ui/lib, hooks/    theme, class names, toasts, small DOM helpers
src/ui/icons/         inline SVG icons
src/ui/styles/        Tailwind entry, tokens, fonts
```

`@/` is `src/`. Import siblings by path (`@/ui/components/button`), not
through barrel files.

## Solid 2

Solid 2 differs from Solid 1 and from React. Before writing components,
read `node_modules/solid-js/CHEATSHEET.md` (from `web/`); the diagnostics
guide is `node_modules/solid-js/skills/reactivity-diagnostics/SKILL.md`.
The rules that matter most here:

- Read props as `props.x`; never destructure them. Pass values
  (`value={count()}`), not accessors.
- `createEffect(compute, apply)`: the first function tracks, the second
  does the side effect. Component setup and teardown is
  `onSettled(() => { ...; return cleanup })`.
- No signal writes in a component body, memo or effect compute. Write from
  event handlers, `onSettled`, or actions.
- No reactive reads at the top of a component body. Read in JSX, a memo, or
  an effect's compute. Hooks take accessors: `useThing(() => props.id)`.
- Classes use the array/object form: `class={["card", props.class, { active: on() }]}`.
- Attributes are lowercase HTML (`tabindex`, `for`, `readonly`); handlers
  stay camelCase (`onClick`).
- Fix dev-mode diagnostics (`[CODE] message` in the console) at the cause.
  Never silence one with `untrack`.

Shared client state is a module-level signal or store in `src/lib`
(this app never renders on the server). Memos and effects at module scope
need `createRoot`.

## Components

Interactive behaviour comes from UI SDK: dialogs, menus, popovers, selects,
comboboxes, tabs, tooltips, sliders, switches, checkboxes, toasts. Its docs
ship with the package: start at `node_modules/@ui-sdk/solid/docs/llms.txt`,
then the page for the component (`docs/components/<name>.md`). Feature code
does not import `@ui-sdk/solid` directly; it uses the styled wrappers in
`src/ui/components`, which keep the class names and variants of the design
system. Style state through the data attributes UI SDK sets (`data-open`,
`data-pressed`, `data-highlighted`, ...).

If UI SDK has no primitive for something, write it in `src/ui/components`
rather than adding a component library.

Icons are components in `src/ui/icons` named after the Lucide icon they
draw (`ChevronDownIcon`). Add an icon there when a screen needs a new one.

## Talking to the API

`src/api/client.ts` exposes every operation by its `operationId`:

```ts
import { api, apiUrl, isApiError } from "@/api/client"
import type { Clip } from "@/api/schema.gen"

const clip = await api.getClip({ path: { clipId } })
const page = await api.listFeed({ query: { sort: "top", cursor } })
await api.putMyAvatar({ body: file }) // raw bytes, Content-Type from the Blob
const poster = apiUrl("getClipThumbnail", { path: { clipId }, query: { v } })
```

- Errors reject with `ApiError` (`status`, `code`, `message`, `details`).
  Branch on `code` (`isApiError(error, "username_taken")`), and show
  `errorMessage(error)` from `@/lib/error-message` to people.
- Lists are `{ items, nextCursor }`. Actions without a result resolve with
  `undefined` (HTTP 204).
- Never call an unversioned `/api/...` URL, and never build an API URL by
  hand; use `api` or `apiUrl`.

**Reads** are wrapped in the router's `query` so identical calls are shared
and can be invalidated by key. Define them in `src/lib/<feature>-queries.ts`:

```ts
export const getClip = query(
  (clipId: string) => api.getClip({ path: { clipId } }),
  "clip",
)
```

Consume them with Solid's async primitives under a `<Loading>` boundary;
failures go to the nearest `<Errored>`:

```tsx
const clip = createMemo(() => getClip(props.clipId))
return (
  <Loading fallback={<ClipSkeleton />}>
    <h1>{clip().title}</h1>
  </Loading>
)
```

Content that has rendered once stays on screen while a new value loads;
use `isPending(() => clip())` for an "updating" hint.

**Writes** are Solid `action`s. Show the expected result at once with an
optimistic store or signal, then invalidate what the write changed:

```ts
const rename = action(function* (title: string) {
  setOptimisticClip((clip) => {
    clip.title = title
  })
  yield api.updateClip({ path: { clipId }, body: { title } })
  revalidate(getClip.keyFor(clipId))
})
```

Cursor-paged lists use `createInfiniteList` from `@/lib/infinite-list`.

## Text

All user-facing text goes through `t()` / `tp()` from `@alloy/i18n` with the
English sentence as the key; see `packages/i18n/README.md`. The catalog
check in `pnpm lint` covers `web/src`.

## Lint rules worth knowing

- Every `as` assertion (except `as const`) needs a `// SAFETY:` comment
  directly above its statement. For `export const x = y as T`, declare the
  constant first and export it separately so the comment attaches.
- No `Record<string, unknown>`-style dictionaries and no `object` parameters:
  name the type.
- No `console.*`; no conditional `...(cond ? {...} : {})` spreads.
