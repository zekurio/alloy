package db

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io/fs"
	"strings"

	"github.com/jackc/pgx/v5"
)

// Releases up to 0.1.8 migrated with drizzle-orm, which records each applied
// migration in drizzle.__drizzle_migrations as (sha256 of the file, the
// journal's `when`) and applies every journal entry newer than the latest
// recorded `when`. Migrate keeps that bookkeeping exactly, so an instance
// upgraded from one of them resumes where it stopped.
const (
	migrationLock      = "select pg_advisory_lock(hashtext('alloy_migrations'))"
	migrationUnlock    = "select pg_advisory_unlock(hashtext('alloy_migrations'))"
	statementSeparator = "--> statement-breakpoint"
)

type journal struct {
	Entries []struct {
		Tag  string `json:"tag"`
		When int64  `json:"when"`
	} `json:"entries"`
}

// Migrate applies the pending migrations in files (see package migrations)
// and returns the tags it applied. Concurrent callers serialize on an
// advisory lock.
func Migrate(ctx context.Context, databaseURL string, files fs.FS) ([]string, error) {
	config, err := pgx.ParseConfig(databaseURL)
	if err != nil {
		return nil, fmt.Errorf("parse DATABASE_URL: %w", err)
	}
	config.RuntimeParams["timezone"] = "UTC"
	conn, err := pgx.ConnectConfig(ctx, config)
	if err != nil {
		return nil, fmt.Errorf("connect for migrations: %w", err)
	}
	defer conn.Close(context.WithoutCancel(ctx))

	if _, err := conn.Exec(ctx, migrationLock); err != nil {
		return nil, fmt.Errorf("lock migrations: %w", err)
	}
	defer conn.Exec(context.WithoutCancel(ctx), migrationUnlock) //nolint:errcheck

	return migrate(ctx, conn, files)
}

func migrate(ctx context.Context, conn *pgx.Conn, files fs.FS) ([]string, error) {
	raw, err := fs.ReadFile(files, "meta/_journal.json")
	if err != nil {
		return nil, fmt.Errorf("read migration journal: %w", err)
	}
	var j journal
	if err := json.Unmarshal(raw, &j); err != nil {
		return nil, fmt.Errorf("parse migration journal: %w", err)
	}

	for _, statement := range []string{
		`create schema if not exists drizzle`,
		`create table if not exists drizzle.__drizzle_migrations (
			id serial primary key,
			hash text not null,
			created_at bigint
		)`,
	} {
		if _, err := conn.Exec(ctx, statement); err != nil {
			return nil, fmt.Errorf("prepare migration table: %w", err)
		}
	}

	var latest int64
	err = conn.QueryRow(ctx,
		`select created_at from drizzle.__drizzle_migrations order by created_at desc limit 1`,
	).Scan(&latest)
	if err != nil && !IsNoRows(err) {
		return nil, fmt.Errorf("read applied migrations: %w", err)
	}

	var applied []string
	err = pgx.BeginFunc(ctx, conn, func(tx pgx.Tx) error {
		for _, entry := range j.Entries {
			if entry.When <= latest {
				continue
			}
			sql, err := fs.ReadFile(files, entry.Tag+".sql")
			if err != nil {
				return fmt.Errorf("read migration %s: %w", entry.Tag, err)
			}
			for statement := range strings.SplitSeq(string(sql), statementSeparator) {
				if strings.TrimSpace(statement) == "" {
					continue
				}
				if _, err := tx.Exec(ctx, statement); err != nil {
					return fmt.Errorf("apply migration %s: %w", entry.Tag, err)
				}
			}
			sum := sha256.Sum256(sql)
			if _, err := tx.Exec(ctx,
				`insert into drizzle.__drizzle_migrations (hash, created_at) values ($1, $2)`,
				hex.EncodeToString(sum[:]), entry.When,
			); err != nil {
				return fmt.Errorf("record migration %s: %w", entry.Tag, err)
			}
			applied = append(applied, entry.Tag)
		}
		return nil
	})
	if err != nil {
		return nil, err
	}
	return applied, nil
}
