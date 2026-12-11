import { createSignal, type Accessor } from "solid-js"

import { createLocalStorageDriver } from "@/ui/lib/local-storage"

export type PlayerVolumeState = {
  volume: number
  muted: boolean
}

const STORAGE_KEY = "alloy.player-volume"
const PERSIST_INTERVAL_MS = 200
const storage = createLocalStorageDriver(
  STORAGE_KEY,
  (value): PlayerVolumeState =>
    isPlayerVolume(value)
      ? normalizePlayerVolume(value)
      : defaultPlayerVolume(),
)

// `state` is the source of truth for handlers, which must see a write at
// once; the signal carries it to rendering, which sees it after the flush.
let state: PlayerVolumeState | null = null
const [volumeSignal, setVolumeSignal] =
  createSignal<PlayerVolumeState>(readPlayerVolume())
let pendingPersistence: PlayerVolumeState | null = null
let persistTimer: number | null = null
let lastPersistedAt = 0
let listeningToWindow = false

/** The shared volume preference, following other players and tabs. */
export function usePlayerVolume(): Accessor<PlayerVolumeState> {
  ensureWindowListeners()
  return volumeSignal
}

/** The current volume, for handlers that must not wait for a render. */
export function readPlayerVolume(): PlayerVolumeState {
  state ??= storage.read()
  return state
}

export function writePlayerVolume(next: PlayerVolumeState): void {
  const normalized = normalizePlayerVolume(next)
  const current = readPlayerVolume()
  if (
    normalized.volume === current.volume &&
    normalized.muted === current.muted
  ) {
    return
  }

  state = normalized
  pendingPersistence = normalized
  schedulePersistence()
  setVolumeSignal(normalized)
}

export function flushPlayerVolume(): void {
  if (!pendingPersistence) return
  if (persistTimer !== null) window.clearTimeout(persistTimer)
  persistTimer = null
  const pending = pendingPersistence
  pendingPersistence = null
  lastPersistedAt = Date.now()
  storage.write(pending)
}

function schedulePersistence(): void {
  if (persistTimer !== null) return
  persistTimer = window.setTimeout(
    flushPlayerVolume,
    Math.max(0, PERSIST_INTERVAL_MS - (Date.now() - lastPersistedAt)),
  )
}

function ensureWindowListeners(): void {
  if (listeningToWindow) return
  listeningToWindow = true
  window.addEventListener("storage", handleStorage)
  window.addEventListener("pagehide", flushPlayerVolume)
}

function handleStorage(event: StorageEvent): void {
  if (event.key !== STORAGE_KEY) return
  if (persistTimer !== null) window.clearTimeout(persistTimer)
  persistTimer = null
  pendingPersistence = null
  lastPersistedAt = Date.now()

  const next = storage.refresh()
  const current = readPlayerVolume()
  if (next.volume === current.volume && next.muted === current.muted) return
  state = next
  setVolumeSignal(next)
}

function isPlayerVolume(value: unknown): value is PlayerVolumeState {
  if (typeof value !== "object" || value === null) return false
  if (!("volume" in value) || !("muted" in value)) return false
  return (
    typeof value.volume === "number" &&
    Number.isFinite(value.volume) &&
    typeof value.muted === "boolean"
  )
}

function normalizePlayerVolume(value: PlayerVolumeState): PlayerVolumeState {
  return {
    volume: Math.max(0, Math.min(1, value.volume)),
    muted: value.muted,
  }
}

function defaultPlayerVolume(): PlayerVolumeState {
  return { volume: 1, muted: false }
}
