import { createHash } from "node:crypto"
import { gzipSync } from "node:zlib"

import {
  GAME_DETECTION_CATALOG_SCHEMA_VERSION,
  isObjectRecord,
  isStringValue,
  type GameDetectionCatalog,
  type GameDetectionEntry,
  type GameDetectionRule,
  type GameDetectionRuleOs,
} from "@alloy/contracts"
import { safeParse, t } from "@alloy/contracts/schema"
import { createLogger } from "@alloy/logging"
import { errorMessage } from "@alloy/server/runtime/error-message"

import rawOverrides from "./detection-overrides.json" with { type: "json" }

const logger = createLogger("game-detection")

const DISCORD_DETECTABLE_URL =
  "https://discord.com/api/v9/applications/detectable"
const DISCORD_FETCH_TIMEOUT_MS = 15_000
// Discord's raw detectable payload is ~13 MB today and keeps growing.
const DISCORD_MAX_BODY_BYTES = 64 * 1024 * 1024
const DISCORD_MAX_ROWS = 100_000

const FULL_CACHE_TTL_MS = 24 * 60 * 60 * 1000
const STALE_RETRY_DELAY_MS = 15 * 60 * 1000
const FALLBACK_RETRY_DELAY_MS = 5 * 60 * 1000

// Runtimes that start many native Linux programs under their own binary name.
// A Linux rule with no command-line argument check would match every script or
// app running on that runtime; rules that also require `args` (like `>java`
// for Minecraft) stay allowed.
const SHARED_LINUX_RUNTIMES = new Set([
  "dotnet",
  "electron",
  "godot",
  "java",
  "love",
  "mono",
  "node",
  "python",
  "python3",
])

const VANILLA_MINECRAFT_ARG = "net.minecraft.client.main.Main"

// Discord's database only lists vanilla Minecraft's main class. Expand it so
// Forge, NeoForge, Fabric, Quilt, and third-party launchers match on both
// Windows and Linux without hardcoding game rules in the desktop binary.
const MODDED_MINECRAFT_ARGS = [
  "--launchTarget fmlclient",
  "--launchTarget forgeclient",
  "--launchTarget forge_client",
  "--launchTarget neoforgeclient",
  "net.neoforged.fml.startup.Client",
  "net.fabricmc.loader.impl.launch.knot.KnotClient",
  "net.fabricmc.loader.launch.knot.KnotClient",
  "org.quiltmc.loader.impl.launch.knot.KnotClient",
  "net.minecraft.launchwrapper.Launch",
  "org.prismlauncher.EntryPoint",
  "org.polymc.EntryPoint",
  "org.multimc.EntryPoint",
  "com.modrinth.theseus.MinecraftLaunch",
] as const

const OverrideOsSchema = t.enum(["win32", "linux"])

const OverrideRuleSchema = t.object({
  os: OverrideOsSchema,
  path: t.string(),
  exactName: t.boolean().optional(),
  args: t.string().optional(),
  isLauncher: t.boolean().optional(),
})

const OverridePatchSchema = t.object({
  id: t.string(),
  name: t.string().optional(),
  iconHash: t.string().optional(),
  addRules: t.array(OverrideRuleSchema).optional(),
  addSteamAppIds: t.array(t.string()).optional(),
})

const OverrideRemovalSchema = t.object({
  id: t.string(),
  os: OverrideOsSchema,
  path: t.string(),
  exactName: t.boolean().optional(),
  args: t.string().optional(),
  isLauncher: t.boolean().optional(),
})

const OverridesFileSchema = t.object({
  patches: t.array(OverridePatchSchema),
  removeRules: t.array(OverrideRemovalSchema),
})

type OverridesFile = t.infer<typeof OverridesFileSchema>

function loadOverrides(): OverridesFile {
  const parsed = safeParse(OverridesFileSchema, rawOverrides)
  if (!parsed.success) {
    throw new Error(
      `Invalid game detection overrides: ${parsed.error.issues.map((issue) => issue.message).join("; ")}`,
    )
  }
  return parsed.data
}

const overrides = loadOverrides()

export interface CompiledGameDetectionCatalog {
  readonly json: Uint8Array<ArrayBuffer>
  readonly gzip: Uint8Array<ArrayBuffer>
  readonly etag: string
  readonly isFallback: boolean
}

interface CacheState {
  compiled: CompiledGameDetectionCatalog
  nextRefreshAt: number
  lastModified: string | null
}

let cachedState: CacheState | null = null
let inFlightRefresh: Promise<CompiledGameDetectionCatalog> | null = null

interface MutableGameEntry {
  id: string
  name: string
  iconHash: string | null
  steamAppIds: Set<string>
  rules: Map<string, GameDetectionRule>
}

function normalizeRulePath(rawPath: string): string {
  return rawPath
    .replaceAll("\\", "/")
    .trim()
    .replace(/^\/+/, "")
    .replace(/\/+$/, "")
    .toLowerCase()
}

function pathBasename(path: string): string {
  const slash = path.lastIndexOf("/")
  return slash === -1 ? path : path.slice(slash + 1)
}

function compareCodeUnits(left: string, right: string): number {
  if (left < right) return -1
  if (left > right) return 1
  return 0
}

function ruleKey(rule: GameDetectionRule): string {
  return `${rule.os}\0${rule.isLauncher ? "1" : "0"}\0${rule.exactName ? "1" : "0"}\0${rule.path}\0${rule.args ?? ""}`
}

function makeRule(
  os: GameDetectionRuleOs,
  rawPath: string,
  exactName: boolean,
  rawArgs: string | undefined,
  isLauncher = false,
): GameDetectionRule | null {
  const path = normalizeRulePath(rawPath)
  if (!path) return null
  const args = rawArgs?.trim() ?? ""
  if (
    os === "linux" &&
    args.length === 0 &&
    SHARED_LINUX_RUNTIMES.has(pathBasename(path))
  ) {
    return null
  }
  const rule: GameDetectionRule = { path, os }
  if (exactName) rule.exactName = true
  if (args.length > 0) rule.args = args
  if (isLauncher) rule.isLauncher = true
  return rule
}

function addRule(entry: MutableGameEntry, rule: GameDetectionRule | null) {
  if (!rule) return
  entry.rules.set(ruleKey(rule), rule)
}

function addMinecraftExpansions(
  entry: MutableGameEntry,
  os: GameDetectionRuleOs,
  jvm: string,
) {
  for (const args of MODDED_MINECRAFT_ARGS) {
    addRule(entry, makeRule(os, jvm, true, args))
  }
  // Third-party Windows launchers often invoke java.exe rather than javaw.exe.
  if (os === "win32" && jvm === "javaw.exe") {
    addRule(entry, makeRule("win32", "java.exe", true, VANILLA_MINECRAFT_ARG))
    for (const args of MODDED_MINECRAFT_ARGS) {
      addRule(entry, makeRule("win32", "java.exe", true, args))
    }
  }
}

function readTrimmedString(value: unknown): string {
  return isStringValue(value) ? value.trim() : ""
}

export function buildGameDetectionCatalog(
  rawRows: readonly unknown[],
  generatedAt: string,
): GameDetectionCatalog {
  const entries = new Map<string, MutableGameEntry>()

  const limit = Math.min(rawRows.length, DISCORD_MAX_ROWS)
  for (let index = 0; index < limit; index += 1) {
    const row = rawRows[index]
    if (!isObjectRecord(row)) continue

    const id = readTrimmedString(row.id)
    const name = readTrimmedString(row.name)
    if (!id || !name) continue

    const iconHash = readTrimmedString(row.icon_hash) || null
    const entry: MutableGameEntry = {
      id,
      name,
      iconHash,
      steamAppIds: new Set(),
      rules: new Map(),
    }

    if (Array.isArray(row.third_party_skus)) {
      for (const sku of row.third_party_skus) {
        if (!isObjectRecord(sku)) continue
        if (readTrimmedString(sku.distributor) !== "steam") continue
        const appId = readTrimmedString(sku.id)
        if (appId) entry.steamAppIds.add(appId)
      }
    }

    if (Array.isArray(row.executables)) {
      for (const rawExecutable of row.executables) {
        if (!isObjectRecord(rawExecutable)) continue

        const isLauncher = rawExecutable.is_launcher === true
        let os = readTrimmedString(rawExecutable.os)
        const rawName = readTrimmedString(rawExecutable.name)
        const args = readTrimmedString(rawExecutable.arguments)
        if (!rawName) continue

        // Discord lists Java games (e.g. Minecraft) under darwin `>java` with
        // no Linux entry. The command-line arguments identify the game, so the
        // same rule works on Linux.
        if (
          !isLauncher &&
          os === "darwin" &&
          rawName === ">java" &&
          args.length > 0
        ) {
          os = "linux"
        }
        if (os !== "win32" && os !== "linux") continue

        const exactName = rawName.startsWith(">")
        const pathPart = exactName ? rawName.slice(1) : rawName
        const rule = makeRule(os, pathPart, exactName, args, isLauncher)
        if (!rule) continue

        addRule(entry, rule)
        if (!isLauncher && exactName && args === VANILLA_MINECRAFT_ARG) {
          addMinecraftExpansions(entry, os, rule.path)
        }
      }
    }

    entries.set(id, entry)
  }

  for (const removal of overrides.removeRules) {
    const entry = entries.get(removal.id)
    if (!entry) continue
    const normalized = makeRule(
      removal.os,
      removal.path,
      removal.exactName === true,
      removal.args,
      removal.isLauncher === true,
    )
    if (normalized) {
      entry.rules.delete(ruleKey(normalized))
    }
  }

  for (const patch of overrides.patches) {
    const patchName = patch.name?.trim() ?? ""
    const patchIconHash = patch.iconHash?.trim() ?? ""
    let entry = entries.get(patch.id)
    if (!entry) {
      if (!patchName) continue
      entry = {
        id: patch.id,
        name: patchName,
        iconHash: patchIconHash || null,
        steamAppIds: new Set(),
        rules: new Map(),
      }
      entries.set(patch.id, entry)
    } else {
      if (patchName) {
        entry.name = patchName
      }
      if (!entry.iconHash && patchIconHash) {
        entry.iconHash = patchIconHash
      }
    }

    if (patch.addSteamAppIds) {
      for (const rawAppId of patch.addSteamAppIds) {
        const appId = rawAppId.trim()
        if (appId) entry.steamAppIds.add(appId)
      }
    }

    if (patch.addRules) {
      for (const patchRule of patch.addRules) {
        addRule(
          entry,
          makeRule(
            patchRule.os,
            patchRule.path,
            patchRule.exactName === true,
            patchRule.args,
            patchRule.isLauncher === true,
          ),
        )
      }
    }
  }

  const games: GameDetectionEntry[] = []
  for (const entry of entries.values()) {
    const hasPlayableRule = [...entry.rules.values()].some(
      (rule) => !rule.isLauncher,
    )
    if (!hasPlayableRule && entry.steamAppIds.size === 0) continue

    const item: GameDetectionEntry = {
      id: entry.id,
      name: entry.name,
    }
    if (entry.iconHash) {
      item.iconHash = entry.iconHash
    }
    if (entry.steamAppIds.size > 0) {
      item.steamAppIds = [...entry.steamAppIds].sort(compareCodeUnits)
    }
    if (entry.rules.size > 0) {
      item.rules = [...entry.rules.entries()]
        .sort(([left], [right]) => compareCodeUnits(left, right))
        .map(([, rule]) => rule)
    }
    games.push(item)
  }

  games.sort((left, right) => compareCodeUnits(left.id, right.id))

  return {
    schemaVersion: GAME_DETECTION_CATALOG_SCHEMA_VERSION,
    generatedAt,
    games,
  }
}

function compileCatalog(
  catalog: GameDetectionCatalog,
  isFallback: boolean,
): CompiledGameDetectionCatalog {
  // Compute ETag over the game list rather than `generatedAt` so a refresh
  // whose rules did not change keeps the same ETag and answers clients with 304.
  const stableHash = createHash("sha256")
    .update(String(catalog.schemaVersion))
    .update("\0")
    .update(JSON.stringify(catalog.games))
    .digest("hex")
    .slice(0, 32)
  const json = new TextEncoder().encode(JSON.stringify(catalog))
  const gzip = new Uint8Array(gzipSync(json, { level: 6 }))
  return {
    json,
    gzip,
    etag: `"${stableHash}"`,
    isFallback,
  }
}

async function readBoundedResponse(
  response: Response,
  maxBytes: number,
): Promise<Uint8Array> {
  const declaredLength = response.headers.get("content-length")
  if (declaredLength !== null) {
    const parsedLength = Number(declaredLength)
    if (Number.isFinite(parsedLength) && parsedLength > maxBytes) {
      throw new Error("Discord detectable games response was too large.")
    }
  }

  if (!response.body) {
    return new Uint8Array(0)
  }

  const reader = response.body.getReader()
  const chunks: Uint8Array[] = []
  let total = 0
  try {
    while (true) {
      const { done, value } = await reader.read()
      if (done) break
      total += value.byteLength
      if (total > maxBytes) {
        await reader.cancel()
        throw new Error("Discord detectable games response was too large.")
      }
      chunks.push(value)
    }
  } finally {
    reader.releaseLock()
  }

  const combined = new Uint8Array(total)
  let offset = 0
  for (const chunk of chunks) {
    combined.set(chunk, offset)
    offset += chunk.byteLength
  }
  return combined
}

async function refreshCatalog(
  previous: CacheState | null,
): Promise<CompiledGameDetectionCatalog> {
  const now = Date.now()
  const headers = new Headers({ Accept: "application/json" })
  if (previous && !previous.compiled.isFallback && previous.lastModified) {
    headers.set("If-Modified-Since", previous.lastModified)
  }

  try {
    const response = await fetch(DISCORD_DETECTABLE_URL, {
      headers,
      redirect: "error",
      signal: AbortSignal.timeout(DISCORD_FETCH_TIMEOUT_MS),
    })

    if (response.status === 304 && previous && !previous.compiled.isFallback) {
      cachedState = {
        compiled: previous.compiled,
        nextRefreshAt: now + FULL_CACHE_TTL_MS,
        lastModified:
          response.headers.get("last-modified") ?? previous.lastModified,
      }
      return previous.compiled
    }

    if (!response.ok) {
      throw new Error(
        `Discord detectable games request failed with HTTP ${response.status}.`,
      )
    }

    const bytes = await readBoundedResponse(response, DISCORD_MAX_BODY_BYTES)
    const payload: unknown = JSON.parse(new TextDecoder().decode(bytes))
    if (!Array.isArray(payload)) {
      throw new Error("Discord detectable games response was not an array.")
    }

    const catalog = buildGameDetectionCatalog(
      payload,
      new Date(now).toISOString(),
    )
    const compiled = compileCatalog(catalog, false)
    cachedState = {
      compiled,
      nextRefreshAt: now + FULL_CACHE_TTL_MS,
      lastModified: response.headers.get("last-modified"),
    }
    logger.info(
      `refreshed game detection catalog: ${catalog.games.length} games (${Math.round(compiled.json.byteLength / 1024)} KiB raw, ${Math.round(compiled.gzip.byteLength / 1024)} KiB gzip)`,
    )
    return compiled
  } catch (err) {
    logger.warn(
      `failed to refresh game detection catalog from Discord: ${errorMessage(err, "Unknown error")}`,
    )
    if (previous) {
      const retryDelay = previous.compiled.isFallback
        ? FALLBACK_RETRY_DELAY_MS
        : STALE_RETRY_DELAY_MS
      cachedState = {
        compiled: previous.compiled,
        nextRefreshAt: now + retryDelay,
        lastModified: previous.lastModified,
      }
      return previous.compiled
    }

    const fallback = compileCatalog(
      buildGameDetectionCatalog([], new Date(now).toISOString()),
      true,
    )
    cachedState = {
      compiled: fallback,
      nextRefreshAt: now + FALLBACK_RETRY_DELAY_MS,
      lastModified: null,
    }
    return fallback
  }
}

function startBackgroundRefresh(
  previous: CacheState | null,
): Promise<CompiledGameDetectionCatalog> {
  if (!inFlightRefresh) {
    inFlightRefresh = refreshCatalog(previous).finally(() => {
      inFlightRefresh = null
    })
  }
  return inFlightRefresh
}

export async function getGameDetectionCatalog(): Promise<CompiledGameDetectionCatalog> {
  const now = Date.now()
  if (cachedState && now < cachedState.nextRefreshAt) {
    return cachedState.compiled
  }

  // Serve a stale full catalog immediately while refreshing in the background
  // so clients never block on an upstream Discord fetch after the 24h TTL.
  if (cachedState && !cachedState.compiled.isFallback) {
    void startBackgroundRefresh(cachedState)
    return cachedState.compiled
  }

  return startBackgroundRefresh(cachedState)
}
