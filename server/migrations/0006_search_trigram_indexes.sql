CREATE EXTENSION IF NOT EXISTS pg_trgm;--> statement-breakpoint
CREATE INDEX "clip_listed_title_trgm_idx" ON "clip" USING gin ("title" gin_trgm_ops) WHERE "clip"."status" = 'ready' and "clip"."privacy" = 'public';--> statement-breakpoint
CREATE INDEX "clip_listed_description_trgm_idx" ON "clip" USING gin ("description" gin_trgm_ops) WHERE "clip"."status" = 'ready' and "clip"."privacy" = 'public';--> statement-breakpoint
CREATE INDEX "clip_listed_game_trgm_idx" ON "clip" USING gin ("game" gin_trgm_ops) WHERE "clip"."status" = 'ready' and "clip"."privacy" = 'public';--> statement-breakpoint
CREATE INDEX "clip_listed_author_idx" ON "clip" USING btree ("author_id") WHERE "clip"."status" = 'ready' and "clip"."privacy" = 'public';--> statement-breakpoint
CREATE INDEX "clip_listed_game_idx" ON "clip" USING btree ("game_id","game","media_kind","author_id") WHERE "clip"."status" = 'ready' and "clip"."privacy" = 'public';--> statement-breakpoint
CREATE INDEX "game_name_trgm_idx" ON "game" USING gin ("name" gin_trgm_ops);--> statement-breakpoint
CREATE INDEX "game_slug_trgm_idx" ON "game" USING gin ("slug" gin_trgm_ops);--> statement-breakpoint
CREATE INDEX "user_username_trgm_idx" ON "user" USING gin ("username" gin_trgm_ops);