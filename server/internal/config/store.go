package config

import (
	"context"
	"encoding/json"
	"fmt"
	"log/slog"
	"reflect"
	"sync"
	"sync/atomic"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgxpool"

	"github.com/zekurio/alloy/server/internal/db"
	"github.com/zekurio/alloy/server/internal/env"
)

// instance_setting keys outside the config sections.
const (
	oidcClientSecretKey = "oidcClientSecret"
	setupKey            = "setup"
)

// Store holds the resolved settings. Reads are lock-free loads of an
// immutable snapshot; saves are serialized among themselves, write Postgres
// first, and swap the snapshot only after the transaction commits.
type Store struct {
	pool *pgxpool.Pool
	log  *slog.Logger

	// Immutable after Load.
	defaults    Values
	envSecret   string
	storage     Storage
	authBaseURL string

	// writeMu serializes saves, so a PATCH laid over the current values
	// cannot lose a concurrent save. Readers never take it.
	writeMu  sync.Mutex
	snapshot atomic.Pointer[snapshot]
	setup    atomic.Bool

	listenersMu sync.Mutex
	listeners   map[int]func(Section)
	nextID      int
}

// snapshot is never modified after it is published.
type snapshot struct {
	values Values
	// savedSecret is the OIDC client secret saved in the admin settings, or
	// "" when none is saved.
	savedSecret string
}

// Storage is the deploy-time storage configuration, read-only.
type Storage struct {
	ClipsPath      string `json:"clipsPath"`
	ThumbnailsPath string `json:"thumbnailsPath"`
	AssetsPath     string `json:"assetsPath"`
}

// Load reads the environment defaults and the saved overrides, drops saved
// values that now equal their default (the environment caught up with the
// admin's choice), and logs each environment variable a saved value
// overrides. Invalid ALLOY_* variables fail with an error naming them.
// Saved values that no longer validate are ignored, not fatal.
func Load(ctx context.Context, pool *pgxpool.Pool, e *env.Env, log *slog.Logger) (*Store, error) {
	defaults, err := parseEnv(e)
	if err != nil {
		return nil, err
	}
	s := &Store{
		pool:      pool,
		log:       log.With("scope", "config"),
		defaults:  defaults.values,
		envSecret: defaults.oidcClientSecret,
		storage: Storage{
			ClipsPath:      e.Storage.ClipsPath,
			ThumbnailsPath: e.Storage.ThumbnailsPath,
			AssetsPath:     e.Storage.AssetsPath,
		},
		authBaseURL: e.PublicServerURL,
		listeners:   map[int]func(Section){},
	}

	rows, err := s.readRows(ctx)
	if err != nil {
		return nil, err
	}

	next := &snapshot{}
	for _, section := range Sections {
		overrides, err := s.loadSection(ctx, section, rows[string(section)], defaults.set[section])
		if err != nil {
			return nil, err
		}
		s.applyResolved(&next.values, section, overrides)
	}

	if raw, ok := rows[oidcClientSecretKey]; ok {
		var secret string
		if json.Unmarshal(raw, &secret) == nil {
			next.savedSecret = secret
		}
	}
	// A saved secret equal to the environment's is no override, like any
	// other default value.
	if next.savedSecret != "" && next.savedSecret == s.envSecret {
		if _, err := pool.Exec(ctx, `delete from instance_setting where key = $1`, oidcClientSecretKey); err != nil {
			return nil, fmt.Errorf("drop stale oidc client secret: %w", err)
		}
		next.savedSecret = ""
	}
	if next.savedSecret != "" && s.envSecret != "" {
		s.log.Info("ALLOY_OIDC_CLIENT_SECRET is set, but a secret saved in the admin settings overrides it.")
	}

	if raw, ok := rows[setupKey]; ok {
		var setup struct {
			SetupComplete bool `json:"setupComplete"`
		}
		if json.Unmarshal(raw, &setup) == nil {
			s.setup.Store(setup.SetupComplete)
		}
	}

	s.snapshot.Store(next)
	return s, nil
}

// readRows loads every row the store needs in one query.
func (s *Store) readRows(ctx context.Context) (map[string]json.RawMessage, error) {
	keys := make([]string, 0, len(Sections)+2)
	for _, section := range Sections {
		keys = append(keys, string(section))
	}
	keys = append(keys, oidcClientSecretKey, setupKey)

	rows, err := s.pool.Query(ctx, `select key, value from instance_setting where key = any($1)`, keys)
	if err != nil {
		return nil, fmt.Errorf("read instance settings: %w", err)
	}
	out := map[string]json.RawMessage{}
	var key string
	var value []byte
	_, err = pgx.ForEachRow(rows, []any{&key, &value}, func() error {
		out[key] = json.RawMessage(value)
		return nil
	})
	if err != nil {
		return nil, fmt.Errorf("read instance settings: %w", err)
	}
	return out, nil
}

// loadSection returns a section's saved overrides, rewriting the row when
// some of them now equal their default.
func (s *Store) loadSection(ctx context.Context, section Section, row json.RawMessage, set []envSetting) (tree, error) {
	stored := tree{}
	if row != nil {
		if parsed, err := decodeTree(row); err == nil {
			if obj, ok := parsed.(tree); ok {
				stored = obj
			}
		}
	}

	value, problems := s.resolveSection(section, stored)
	if len(problems) > 0 {
		// Kept as stored: resolving logs and falls back to the defaults, and
		// a later environment change may make the saved values valid again.
		return stored, nil
	}
	overrides := sectionOverrides(value, s.defaultOf(section))
	if row != nil && (len(overrides) == 0 || !reflect.DeepEqual(any(overrides), any(stored))) {
		if err := writeOverrides(ctx, s.pool, section, overrides); err != nil {
			return nil, err
		}
	}
	for _, setting := range set {
		if hasPath(overrides, setting.path) {
			s.log.Info(setting.name + " is set, but a value saved in the admin settings overrides it.")
		}
	}
	return overrides, nil
}

// resolveSection lays overrides over a section's defaults and returns the
// resolved value (any of the section structs) and its problems.
func (s *Store) resolveSection(section Section, overrides tree) (any, issues) {
	d := s.defaults
	switch section {
	case SectionAuth:
		v, is := resolve(d.Auth, overrides)
		return v, is
	case SectionOIDC:
		v, is := resolve(d.OIDC, overrides)
		return v, is
	case SectionAppearance:
		v, is := resolve(d.Appearance, overrides)
		return v, is
	case SectionTranscoding:
		v, is := resolve(d.Transcoding, overrides)
		return v, is
	case SectionUploadLimits:
		v, is := resolve(d.UploadLimits, overrides)
		return v, is
	case SectionLimits:
		v, is := resolve(d.Limits, overrides)
		return v, is
	}
	panic("config: unknown section " + string(section))
}

func (s *Store) defaultOf(section Section) any {
	d := s.defaults
	switch section {
	case SectionAuth:
		return d.Auth
	case SectionOIDC:
		return d.OIDC
	case SectionAppearance:
		return d.Appearance
	case SectionTranscoding:
		return d.Transcoding
	case SectionUploadLimits:
		return d.UploadLimits
	case SectionLimits:
		return d.Limits
	}
	panic("config: unknown section " + string(section))
}

// applyResolved sets one section of values to its defaults with overrides
// on top. Saved values that no longer validate, say after an environment
// change, are skipped rather than failing.
func (s *Store) applyResolved(values *Values, section Section, overrides tree) {
	resolved, problems := s.resolveSection(section, overrides)
	if len(problems) > 0 {
		s.log.Error(fmt.Sprintf("Ignoring the saved %s settings, which no longer validate: %s: %s",
			section, problems[0].Path, problems[0].Message))
		resolved = s.defaultOf(section)
	}
	switch v := resolved.(type) {
	case Auth:
		values.Auth = v
	case OIDC:
		values.OIDC = v.Clone()
	case Appearance:
		values.Appearance = v.Clone()
	case Transcoding:
		values.Transcoding = v.Clone()
	case UploadLimits:
		values.UploadLimits = v
	case Limits:
		values.Limits = v.Clone()
	}
}

// --- reads ---------------------------------------------------------------

func (s *Store) current() *snapshot { return s.snapshot.Load() }

// OpenRegistrations reports whether anyone may sign up with a passkey.
func (s *Store) OpenRegistrations() bool { return s.current().values.Auth.OpenRegistrations }

// PasskeyEnabled reports whether passkey sign-in and sign-up are on.
func (s *Store) PasskeyEnabled() bool { return s.current().values.Auth.PasskeyEnabled }

// RequireAuthToBrowse reports whether browsing needs an active session.
func (s *Store) RequireAuthToBrowse() bool { return s.current().values.Auth.RequireAuthToBrowse }

// Auth returns the sign-in settings.
func (s *Store) Auth() Auth { return s.current().values.Auth }

// OIDC returns a copy of the provider settings.
func (s *Store) OIDC() OIDC { return s.current().values.OIDC.Clone() }

// OIDCClientSecret returns the client secret in use, saved or from the
// environment, or "" when there is none.
func (s *Store) OIDCClientSecret() string {
	if saved := s.current().savedSecret; saved != "" {
		return saved
	}
	return s.envSecret
}

// OIDCUsable reports whether sign-in can use the provider: it is enabled and
// has a client secret. Checking it here means no caller can surface an
// enabled but secretless provider.
func (s *Store) OIDCUsable() bool {
	snap := s.current()
	return snap.values.OIDC.Enabled && (snap.savedSecret != "" || s.envSecret != "")
}

// OIDCClientSecretSource says where the secret in use comes from.
func (s *Store) OIDCClientSecretSource() SecretSource {
	if s.current().savedSecret != "" {
		return SecretFromSettings
	}
	if s.envSecret != "" {
		return SecretFromEnvironment
	}
	return SecretNone
}

// Appearance returns a copy of the appearance settings.
func (s *Store) Appearance() Appearance { return s.current().values.Appearance.Clone() }

// Transcoding returns a copy of the encoding settings.
func (s *Store) Transcoding() Transcoding { return s.current().values.Transcoding.Clone() }

// UploadLimits returns the upload limits.
func (s *Store) UploadLimits() UploadLimits { return s.current().values.UploadLimits }

// Limits returns a copy of the account and upload-ticket limits.
func (s *Store) Limits() Limits { return s.current().values.Limits.Clone() }

// Values returns a copy of every section.
func (s *Store) Values() Values { return s.current().values.Clone() }

// Defaults returns a copy of what every section resolves to without saved
// values.
func (s *Store) Defaults() Values { return s.defaults.Clone() }

// Storage returns the deploy-time storage roots.
func (s *Store) Storage() Storage { return s.storage }

// SetupComplete reports whether the first admin exists.
func (s *Store) SetupComplete() bool { return s.setup.Load() }

// CompleteSetup runs create, which makes the first admin, and records setup
// as done in the same transaction.
func (s *Store) CompleteSetup(ctx context.Context, create func(tx pgx.Tx) error) error {
	err := db.Tx(ctx, s.pool, func(tx pgx.Tx) error {
		if err := create(tx); err != nil {
			return err
		}
		return writeSetting(ctx, tx, setupKey, json.RawMessage(`{"setupComplete":true}`))
	})
	if err != nil {
		return err
	}
	s.setup.Store(true)
	return nil
}

// Subscribe registers fn to run after every committed save, with the section
// that changed. fn runs synchronously while saves are serialized, so it must
// return quickly and must not save config itself. The returned function
// unsubscribes.
func (s *Store) Subscribe(fn func(Section)) (unsubscribe func()) {
	s.listenersMu.Lock()
	defer s.listenersMu.Unlock()
	id := s.nextID
	s.nextID++
	s.listeners[id] = fn
	return func() {
		s.listenersMu.Lock()
		defer s.listenersMu.Unlock()
		delete(s.listeners, id)
	}
}

func (s *Store) notify(section Section) {
	s.listenersMu.Lock()
	fns := make([]func(Section), 0, len(s.listeners))
	for _, fn := range s.listeners {
		fns = append(fns, fn)
	}
	s.listenersMu.Unlock()
	for _, fn := range fns {
		func() {
			defer func() {
				if r := recover(); r != nil {
					s.log.Error("config listener panicked", "panic", r)
				}
			}()
			fn(section)
		}()
	}
}

// --- writes --------------------------------------------------------------

// save persists one section's value, running extra inside the same
// transaction, and publishes the new snapshot after commit. Only values that
// differ from the section's defaults are stored, so saving a default hands
// that setting back to the environment. The caller holds writeMu.
func (s *Store) save(ctx context.Context, section Section, value any, secret *string, extra func(tx pgx.Tx, resolved Values) error) error {
	overrides := sectionOverrides(value, s.defaultOf(section))
	prev := s.current()
	next := &snapshot{values: prev.values.Clone(), savedSecret: prev.savedSecret}
	s.applyResolved(&next.values, section, overrides)
	if secret != nil {
		next.savedSecret = *secret
	}

	err := db.Tx(ctx, s.pool, func(tx pgx.Tx) error {
		if err := writeOverrides(ctx, tx, section, overrides); err != nil {
			return err
		}
		if secret != nil {
			if *secret == "" {
				if _, err := tx.Exec(ctx, `delete from instance_setting where key = $1`, oidcClientSecretKey); err != nil {
					return fmt.Errorf("delete oidc client secret: %w", err)
				}
			} else if err := writeSetting(ctx, tx, oidcClientSecretKey, marshalJSON(*secret)); err != nil {
				return err
			}
		}
		if extra != nil {
			return extra(tx, next.values)
		}
		return nil
	})
	if err != nil {
		return err
	}
	s.snapshot.Store(next)
	s.notify(section)
	return nil
}

// writeOverrides stores a section's overrides; a section with none has no
// row.
func writeOverrides(ctx context.Context, q db.Querier, section Section, overrides tree) error {
	if len(overrides) == 0 {
		if _, err := q.Exec(ctx, `delete from instance_setting where key = $1`, string(section)); err != nil {
			return fmt.Errorf("delete %s settings: %w", section, err)
		}
		return nil
	}
	return writeSetting(ctx, q, string(section), marshalJSON(overrides))
}

func writeSetting(ctx context.Context, q db.Querier, key string, value json.RawMessage) error {
	_, err := q.Exec(ctx, `
		insert into instance_setting (key, value, updated_at) values ($1, $2::jsonb, now())
		on conflict (key) do update set value = excluded.value, updated_at = excluded.updated_at`,
		key, string(value))
	if err != nil {
		return fmt.Errorf("write instance setting %s: %w", key, err)
	}
	return nil
}
