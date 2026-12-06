import { getGameDetectionCatalog } from "@alloy/server/games/detection-catalog"
import { Hono } from "hono"

function matchesIfNoneMatch(
  headerValue: string | undefined,
  etag: string,
): boolean {
  if (!headerValue) return false
  if (headerValue.trim() === "*") return true
  const strippedTarget = etag.replace(/^W\//, "")
  for (const rawPart of headerValue.split(",")) {
    const candidate = rawPart.trim().replace(/^W\//, "")
    if (candidate === strippedTarget) return true
  }
  return false
}

function acceptsGzip(headerValue: string | undefined): boolean {
  if (!headerValue) return false
  for (const part of headerValue.split(",")) {
    const [encoding, ...params] = part.trim().toLowerCase().split(";")
    if (encoding?.trim() !== "gzip") continue
    const qParam = params.find((param) => param.trim().startsWith("q="))
    if (!qParam) return true
    const q = Number(qParam.trim().slice(2))
    if (Number.isFinite(q) && q > 0) return true
  }
  return false
}

/**
 * Public desktop helper routes. They carry no session-specific data so desktop
 * clients can fetch them with only the selected server origin, even when
 * browsing requires authentication.
 */
export const desktopRoute = new Hono().get("/game-detections", async (c) => {
  const catalog = await getGameDetectionCatalog()
  const ifNoneMatch = c.req.header("If-None-Match")

  // A client sending If-None-Match already holds a cached full catalog; don't
  // replace it with an overrides-only fallback while Discord is unreachable.
  if (catalog.isFallback && ifNoneMatch) {
    c.header("Cache-Control", "private, no-store")
    c.header("Retry-After", "300")
    return c.json(
      { error: "Game detection catalog upstream is temporarily unavailable." },
      503,
    )
  }

  const cacheControl = catalog.isFallback
    ? "private, no-store"
    : "public, max-age=3600"

  c.header("Cache-Control", cacheControl)
  c.header("ETag", catalog.etag)
  c.header("Vary", "Accept-Encoding")

  if (!catalog.isFallback && matchesIfNoneMatch(ifNoneMatch, catalog.etag)) {
    return c.body(null, 304)
  }

  c.header("Content-Type", "application/json; charset=utf-8")
  if (acceptsGzip(c.req.header("Accept-Encoding"))) {
    c.header("Content-Encoding", "gzip")
    return c.body(catalog.gzip, 200)
  }

  return c.body(catalog.json, 200)
})
