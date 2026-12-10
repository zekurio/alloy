ALTER TABLE "auth_session" DROP CONSTRAINT "auth_session_client_kind_check";--> statement-breakpoint
ALTER TABLE "auth_session" DROP CONSTRAINT "auth_session_device_name_check";--> statement-breakpoint
ALTER TABLE "auth_session" DROP COLUMN "client_kind";--> statement-breakpoint
ALTER TABLE "auth_session" DROP COLUMN "device_name";