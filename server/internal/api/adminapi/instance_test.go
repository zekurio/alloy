package adminapi_test

import (
	"context"
	"net/http"
	"testing"

	"github.com/zekurio/alloy/server/internal/api/adminapi"
	"github.com/zekurio/alloy/server/internal/config"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/testutil"
)

func TestGetInstance(t *testing.T) {
	f := newFixture(t)

	res := spectest.Check(t, f.anon.Get("/api/v1/instance").Expect(t, http.StatusOK), "getInstance")
	if got := res.Header.Get("Cache-Control"); got != "private, no-store" {
		t.Errorf("Cache-Control %q", got)
	}
	if vary := res.Header.Values("Vary"); len(vary) != 0 {
		t.Errorf("Vary %q, want none", vary)
	}
	var body struct {
		Version                   string              `json:"version"`
		UploadLimits              config.UploadLimits `json:"uploadLimits"`
		GameIdentificationEnabled *bool               `json:"gameIdentificationEnabled"`
	}
	res.JSON(t, &body)
	if body.Version != testVersion || body.UploadLimits != f.config.UploadLimits() {
		t.Errorf("body %+v", body)
	}
	if body.GameIdentificationEnabled == nil || *body.GameIdentificationEnabled {
		t.Errorf("gameIdentificationEnabled without a classifier: %s", res.Body)
	}

	// Admin changes apply immediately.
	f.admin.Do(http.MethodPut, "/api/v1/admin/config/upload-limits",
		spectest.Request(t, "replaceAdminUploadLimits", map[string]any{"avatarMaxBytes": 12345})).
		Expect(t, http.StatusOK)
	f.anon.Get("/api/v1/instance").Expect(t, http.StatusOK).JSON(t, &body)
	if body.UploadLimits.AvatarMaxBytes != 12345 {
		t.Errorf("avatarMaxBytes %d after save", body.UploadLimits.AvatarMaxBytes)
	}
}

func TestGetInstanceWithGameIdentification(t *testing.T) {
	f := newFixture(t)
	api := adminapi.New(adminapi.Deps{
		Pool:               f.pool,
		Config:             f.config,
		Sessions:           testutil.Sessions(f.pool),
		Games:              f.games,
		Storage:            f.storage,
		Media:              f.tools,
		Logger:             logx.Discard(),
		Version:            testVersion,
		GameIdentification: true,
		WithAdminAccess:    func(ctx context.Context, fn func() error) error { return fn() },
		Lockout:            func(context.Context, config.SignInMethods) error { return nil },
	})
	router := httpx.NewRouter("/api/v1")
	api.Register(router)
	res := spectest.Check(t, testutil.Serve(t, router).Get("/api/v1/instance").Expect(t, http.StatusOK), "getInstance")
	var body struct {
		GameIdentificationEnabled bool `json:"gameIdentificationEnabled"`
	}
	res.JSON(t, &body)
	if !body.GameIdentificationEnabled {
		t.Errorf("gameIdentificationEnabled with a classifier: %s", res.Body)
	}
}

func TestGetPublicAuthConfig(t *testing.T) {
	f := newFixture(t)
	res := spectest.Check(t, f.anon.Get("/api/v1/instance/auth").Expect(t, http.StatusOK), "getPublicAuthConfig")
	var body struct {
		PasskeyEnabled bool `json:"passkeyEnabled"`
	}
	res.JSON(t, &body)
	if !body.PasskeyEnabled {
		t.Errorf("passkeyEnabled false: %s", res.Body)
	}
}

func TestListLoginBackdrops(t *testing.T) {
	f := newFixture(t)
	author := f.adminID
	thumb := "aa/bb/thumb.jpg"
	shown := f.insertClip(author, nil, "ready", "public", &thumb)
	f.insertClip(author, nil, "ready", "private", &thumb)
	f.insertClip(author, nil, "processing", "public", &thumb)
	f.insertClip(author, nil, "ready", "public", nil)
	var disabled string
	f.scalar(&disabled, `insert into "user" (username, status, disabled_at) values ('gone', 'disabled', now()) returning id::text`)
	f.insertClip(disabled, nil, "ready", "public", &thumb)

	type list struct {
		Items []struct {
			ID           string `json:"id"`
			ThumbVersion string `json:"thumbVersion"`
		} `json:"items"`
	}

	// The backdrop is off by default: no clips.
	res := spectest.Check(t, f.anon.Get("/api/v1/instance/login-backdrops").Expect(t, http.StatusOK), "listLoginBackdrops")
	if got := res.Header.Get("Cache-Control"); got != "no-store" {
		t.Errorf("Cache-Control %q", got)
	}
	var body list
	res.JSON(t, &body)
	if len(body.Items) != 0 {
		t.Fatalf("items while disabled: %s", res.Body)
	}

	f.admin.Do(http.MethodPatch, "/api/v1/admin/config/appearance",
		map[string]any{"loginSplash": map[string]any{"enabled": true}}).Expect(t, http.StatusOK)
	res = spectest.Check(t, f.anon.Get("/api/v1/instance/login-backdrops").Expect(t, http.StatusOK), "listLoginBackdrops")
	res.JSON(t, &body)
	if len(body.Items) != 1 || body.Items[0].ID != shown {
		t.Fatalf("items %s, want only %s", res.Body, shown)
	}
}
