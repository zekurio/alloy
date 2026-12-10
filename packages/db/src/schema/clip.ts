import {
  CLIP_PRIVACY,
  CLIP_STATUS,
  ENCODE_STAGE,
  type ClipPrivacy,
  type ClipStatus,
  type EncodeStage,
  type MediaKind,
} from "@alloy/contracts"
import { sql } from "drizzle-orm"
import {
  bigint,
  boolean,
  check,
  index,
  integer,
  pgTable,
  primaryKey,
  text,
  timestamp,
  uniqueIndex,
  uuid,
} from "drizzle-orm/pg-core"

import { user } from "./auth"
import { game } from "./game"
import { sqlStringList } from "./internal"

export const clip = pgTable(
  "clip",
  {
    id: uuid().primaryKey().defaultRandom(),
    media_kind: text().$type<MediaKind>().notNull().default("video"),

    author_id: uuid()
      .notNull()
      .references(() => user.id, { onDelete: "cascade" }),

    title: text().notNull(),
    description: text(),
    // Non-authoritative display snapshot of the game name. `game_id` is null
    // for unknown games.
    game: text(),
    game_id: uuid().references(() => game.id, {
      onDelete: "set null",
    }),

    // One of `CLIP_PRIVACY`, validated via TypeBox on write paths.
    privacy: text().$type<ClipPrivacy>().notNull().default("public"),

    source_key: text(),
    source_content_type: text(),
    source_video_codec: text(),
    source_audio_codec: text(),
    // RFC 6381 codec parameter string of the stored source (e.g.
    // "avc1.64002a,mp4a.40.2") for canPlayType negotiation; null while the
    // pending upload has not been probed.
    source_codecs: text(),
    source_size_bytes: bigint({ mode: "number" }),
    // Full duration of the stored source; `duration_ms` stays the effective
    // playback duration (equals the trim cut's duration for trimmed clips).
    source_duration_ms: integer(),
    // Compact mono audio derived from the uncut source for editor waveforms.
    waveform_key: text(),
    // Rounded probe fps; 0 = probed but unknown; null = not yet probed.
    source_fps: integer(),
    // Nullable: populated by the finalize step after probing. Clips in
    // 'pending' or 'failed' status may be missing some or all of these.
    duration_ms: integer(),
    width: integer(),
    height: integer(),

    // Poster image. Media processing extracts a server-generated JPEG +
    // BlurHash. A missing thumbnail leaves this null rather than failing the
    // clip — the UI shows a placeholder.
    thumb_key: text(),
    thumb_blur_hash: text(),
    thumb_failed_at: timestamp({ withTimezone: true }),
    // Source-time ms of the frame the owner picked as the poster; null for an
    // automatic poster. Reprocessing keeps a picked poster while the trim
    // still contains its frame.
    thumb_time_ms: integer(),

    view_count: integer().notNull().default(0),

    // Owner trim range in source-time ms. Virtual: the source is never
    // modified; the media pipeline derives a stream-copy cut + renditions from
    // this persisted range. Null = untrimmed.
    trim_start_ms: integer(),
    trim_end_ms: integer(),
    // Storage key of the derived cut for trimmed clips; null = untrimmed.
    cut_key: text(),
    // RFC 6381 codec string of the committed cut; null for untrimmed clips.
    cut_codecs: text(),

    status: text().$type<ClipStatus>().notNull().default("pending"),
    // Durable ownership deadline for an unfinished upload, derived from the
    // minted ticket; successful byte completion extends it. Set on every
    // pending clip; failed and processing clips clear it.
    upload_cleanup_at: timestamp({ withTimezone: true }),
    // First moment the clip became publicly listed (ready + public). Stamped
    // exactly once: by commitPlayable/commitReady for clips public when the
    // encode finishes, or by the privacy-flip route for the rest. Feeds and
    // the clip.published webhook key off this, never off created_at.
    // Millisecond precision so a JS Date in the feed keyset cursors carries
    // the exact stored value.
    published_at: timestamp({ withTimezone: true, precision: 3 }),
    queue_dismissed_at: timestamp({ withTimezone: true }),
    // Canonical desired-state JSON stamped by commitReady; null until the
    // first encode completes.
    encode_fingerprint: text(),
    // Desired state whose encode terminally failed; quarantines the clip from
    // sweeps until config changes or an operator retries.
    encode_failed_fingerprint: text(),
    encode_progress: integer().notNull().default(0),
    // Transient stage labels for the active encode run; cleared on commitReady/markFailed.
    encode_stage: text().$type<EncodeStage>(),
    encode_tier: text(),
    encode_tier_index: integer(),
    encode_tier_count: integer(),
    encode_run_id: uuid(),
    encode_locked_at: timestamp({ withTimezone: true }),
    encode_attempt: integer().notNull().default(0),
    // The clip row owns its media work. A request id is the durable pending
    // marker; the claimed id lets a completing run avoid clearing a newer
    // request that arrived while it was encoding.
    encode_request_id: uuid(),
    encode_request_force: boolean().notNull().default(false),
    encode_requested_at: timestamp({ withTimezone: true }),
    encode_run_after: timestamp({ withTimezone: true }),
    encode_priority: integer().notNull().default(90),
    encode_claimed_request_id: uuid(),
    // Global media generations make stale clips directly claimable without a
    // persisted sweep job. The exact desired state remains encode_fingerprint.
    encode_generation: integer().notNull().default(0),
    encode_failed_generation: integer(),
    failure_reason: text(),

    created_at: timestamp({ withTimezone: true }).notNull().defaultNow(),
    updated_at: timestamp({ withTimezone: true }).notNull().defaultNow(),
  },
  (t) => [
    check("clip_media_kind_check", sql`${t.media_kind} in ('video', 'image')`),
    check(
      "clip_image_timeline_check",
      sql`${t.media_kind} = 'video' or (${t.duration_ms} is null and ${t.trim_start_ms} is null and ${t.trim_end_ms} is null)`,
    ),
    index("clip_author_idx").on(t.author_id),
    // Home feed hot path: "newest public clips by publish time".
    // Filter on privacy, sort by publishedAt — composite supports both.
    index("clip_privacy_published_idx").on(t.privacy, t.published_at),
    // Top clips are the same for every viewer: only ready public rows
    // participate, so keep the ranking columns first and in route order.
    index("clip_ready_visible_top_idx")
      .on(t.view_count.desc(), t.published_at.desc(), t.id)
      .where(sql`${t.status} = 'ready' and ${t.privacy} = 'public'`),
    index("clip_status_idx").on(t.status),
    index("clip_pending_upload_cleanup_idx")
      .on(t.upload_cleanup_at, t.id)
      .where(
        sql`${t.status} = 'pending' and ${t.upload_cleanup_at} is not null`,
      ),
    index("clip_ready_fingerprint_idx")
      .on(t.id)
      .where(sql`${t.status} = 'ready' and ${t.source_key} is not null`),
    index("clip_thumbnail_sweep_idx")
      .on(t.id)
      .where(
        sql`${t.status} = 'ready' and ${t.source_key} is not null and ${t.thumb_key} is null and ${t.thumb_failed_at} is null`,
      ),
    index("clip_encode_request_claim_idx")
      .on(t.encode_priority, t.encode_run_after, t.encode_requested_at, t.id)
      .where(sql`${t.encode_request_id} is not null`),
    index("clip_encode_generation_claim_idx")
      .on(t.encode_generation, t.id)
      .where(sql`${t.status} = 'ready' and ${t.source_key} is not null`),
    index("clip_encode_active_idx")
      .on(t.encode_locked_at)
      .where(sql`${t.encode_run_id} is not null`),
    index("clip_game_published_idx").on(t.game_id, t.published_at),
    index("clip_ready_visible_game_top_idx")
      .on(t.game_id, t.view_count.desc(), t.published_at.desc(), t.id)
      .where(sql`${t.status} = 'ready' and ${t.privacy} = 'public'`),
    // Global search matches title, description and the game-name snapshot
    // as substrings (ILIKE '%q%'), only over ready public clips. Trigram
    // indexes (pg_trgm, created by the migration) serve queries of three or
    // more characters.
    index("clip_listed_title_trgm_idx")
      .using("gin", t.title.op("gin_trgm_ops"))
      .where(sql`${t.status} = 'ready' and ${t.privacy} = 'public'`),
    index("clip_listed_description_trgm_idx")
      .using("gin", t.description.op("gin_trgm_ops"))
      .where(sql`${t.status} = 'ready' and ${t.privacy} = 'public'`),
    index("clip_listed_game_trgm_idx")
      .using("gin", t.game.op("gin_trgm_ops"))
      .where(sql`${t.status} = 'ready' and ${t.privacy} = 'public'`),
    // Counts of an author's ready public clips (user search ranks by it),
    // answered from the index alone.
    index("clip_listed_author_idx")
      .on(t.author_id)
      .where(sql`${t.status} = 'ready' and ${t.privacy} = 'public'`),
    // Per-game counts of listed clips (games directory, game page, search)
    // from the index alone, and the distinct (game, name snapshot) pairs
    // search skip-scans.
    index("clip_listed_game_idx")
      .on(t.game_id, t.game, t.media_kind, t.author_id)
      .where(sql`${t.status} = 'ready' and ${t.privacy} = 'public'`),
    check(
      "clip_privacy_check",
      sql`${t.privacy} in (${sql.raw(sqlStringList(CLIP_PRIVACY))})`,
    ),
    check(
      "clip_status_check",
      sql`${t.status} in (${sql.raw(sqlStringList(CLIP_STATUS))})`,
    ),
    check(
      "clip_encode_stage_check",
      sql`${t.encode_stage} is null or ${t.encode_stage} in (${sql.raw(sqlStringList(ENCODE_STAGE))})`,
    ),
    check(
      "clip_source_size_bytes_safe_check",
      sql`${t.source_size_bytes} is null or (${t.source_size_bytes} >= 0 and ${t.source_size_bytes} <= 9007199254740991)`,
    ),
  ],
)

// One row per encoded quality tier of a clip. Renditions are progressive
// MP4s (faststart) served via range requests. Rows for a clip are replaced
// atomically when a media run commits, so a clip either has its full ladder
// or none while processing.
export const clipRendition = pgTable(
  "clip_rendition",
  {
    id: uuid().primaryKey().defaultRandom(),
    clip_id: uuid()
      .notNull()
      .references(() => clip.id, { onDelete: "cascade" }),
    // Stable per-tier slug derived from height/fps/codec, e.g. "1080p60".
    name: text().notNull(),
    // Whether this rendition powers OpenGraph/social embeds for the clip.
    is_og: boolean().notNull().default(false),
    height: integer().notNull(),
    width: integer().notNull(),
    fps: integer().notNull(),
    storage_key: text().notNull(),
    // RFC 6381 codec string, e.g. "avc1.64002a,mp4a.40.2", for canPlayType
    // filtering and quality-label disambiguation.
    codecs: text().notNull(),
    size_bytes: bigint({ mode: "number" }).notNull(),
    created_at: timestamp({ withTimezone: true }).notNull().defaultNow(),
  },
  (t) => [
    uniqueIndex("clip_rendition_clip_name_idx").on(t.clip_id, t.name),
    check(
      "clip_rendition_size_bytes_safe_check",
      sql`${t.size_bytes} >= 0 and ${t.size_bytes} <= 9007199254740991`,
    ),
    check("clip_rendition_height_check", sql`${t.height} > 0`),
  ],
)

export const clipMention = pgTable(
  "clip_mention",
  {
    clip_id: uuid()
      .notNull()
      .references(() => clip.id, { onDelete: "cascade" }),
    mentioned_user_id: uuid()
      .notNull()
      .references(() => user.id, { onDelete: "cascade" }),
  },
  (t) => [
    primaryKey({ columns: [t.clip_id, t.mentioned_user_id] }),
    index("clip_mention_user_idx").on(t.mentioned_user_id),
  ],
)

export const clipTag = pgTable(
  "clip_tag",
  {
    clip_id: uuid()
      .notNull()
      .references(() => clip.id, { onDelete: "cascade" }),
    // Bare, lowercase-canonical hashtag (no leading '#').
    tag: text().notNull(),
  },
  (t) => [
    primaryKey({ columns: [t.clip_id, t.tag] }),
    // Reverse lookup for the /tags/:tag page and the tag filter.
    index("clip_tag_tag_idx").on(t.tag),
  ],
)

export const clipView = pgTable(
  "clip_view",
  {
    clip_id: uuid()
      .notNull()
      .references(() => clip.id, { onDelete: "cascade" }),
    viewer_key: text().notNull(),
    // Populated only for signed-in viewers. The chip-ordering query
    // needs this to join on user id without parsing `viewerKey`.
    user_id: uuid().references(() => user.id, {
      onDelete: "set null",
    }),
    created_at: timestamp({ withTimezone: true }).notNull().defaultNow(),
  },
  (t) => [
    primaryKey({ columns: [t.clip_id, t.viewer_key] }),
    // Chip bar: "games the viewer has watched clips in".
    index("clip_view_user_clip_idx").on(t.user_id, t.clip_id),
  ],
)

export type Clip = typeof clip.$inferSelect
export type ClipRendition = typeof clipRendition.$inferSelect
