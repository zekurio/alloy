import type { JSX } from "@solidjs/web"

function tagHref(tag: string): string {
  return `/tags/${encodeURIComponent(tag)}`
}

export function renderHashtagTokens(raw: string): JSX.Element[] {
  const pattern = /#([\p{L}\p{N}_]+)/gu
  const nodes: JSX.Element[] = []
  let lastIndex = 0
  let match: RegExpExecArray | null
  while ((match = pattern.exec(raw)) !== null) {
    const start = match.index
    const end = pattern.lastIndex
    if (start > lastIndex) nodes.push(raw.slice(lastIndex, start))
    const tag = match[1]
    if (!tag) continue
    nodes.push(
      <a href={tagHref(tag.toLowerCase())} class="text-accent hover:underline">
        {"#"}
        {tag}
      </a>,
    )
    lastIndex = end
  }
  if (lastIndex < raw.length) nodes.push(raw.slice(lastIndex))
  return nodes
}
