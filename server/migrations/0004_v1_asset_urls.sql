UPDATE "user" SET "image" = '/api/v1/assets/' || substr("image", 13) WHERE "image" LIKE '/api/assets/%';--> statement-breakpoint
UPDATE "user" SET "banner" = '/api/v1/assets/' || substr("banner", 13) WHERE "banner" LIKE '/api/assets/%';--> statement-breakpoint
UPDATE "game" SET "hero_url" = '/api/v1/assets/' || substr("hero_url", 13) WHERE "hero_url" LIKE '/api/assets/%';--> statement-breakpoint
UPDATE "game" SET "grid_url" = '/api/v1/assets/' || substr("grid_url", 13) WHERE "grid_url" LIKE '/api/assets/%';--> statement-breakpoint
UPDATE "game" SET "logo_url" = '/api/v1/assets/' || substr("logo_url", 13) WHERE "logo_url" LIKE '/api/assets/%';--> statement-breakpoint
UPDATE "game" SET "icon_url" = '/api/v1/assets/' || substr("icon_url", 13) WHERE "icon_url" LIKE '/api/assets/%';
