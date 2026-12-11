package server_test

import (
	"bytes"
	"context"
	"io"
	"mime/multipart"
	"net/http"
	"net/http/httptest"
	"net/textproto"
	"testing"

	"github.com/zekurio/alloy/server/internal/logx"
	"github.com/zekurio/alloy/server/internal/server"
	"github.com/zekurio/alloy/server/internal/spectest"
	"github.com/zekurio/alloy/server/internal/testutil"
)

// pendingOperations are spec operations the server does not route yet. The
// list may only shrink: spectest fails when an entry is in fact registered.
var pendingOperations = []string{}

func newApp(t *testing.T) *server.App {
	t.Helper()
	return newAppWith(t, nil)
}

func newAppWith(t *testing.T, overrides map[string]string) *server.App {
	t.Helper()
	vars := map[string]string{"ALLOY_REQUIRE_AUTH_TO_BROWSE": "false"}
	for name, value := range overrides {
		vars[name] = value
	}
	e := testutil.Env(t, testutil.DatabaseURL(t), vars)
	t.Cleanup(server.SetSteamGridDBBaseURL(fakeSteamGridDB(t)))
	app, err := server.New(context.Background(), e, logx.Discard())
	if err != nil {
		t.Fatalf("build app: %v", err)
	}
	t.Cleanup(app.Close)
	if err := app.Start(context.Background()); err != nil {
		t.Fatalf("start app: %v", err)
	}
	return app
}

func TestRoutesMatchSpec(t *testing.T) {
	app := newApp(t)
	routes := app.Router.Routes()
	spectest.AssertRoutesInSpec(t, routes)
	spectest.AssertSpecCovered(t, routes, pendingOperations...)
}

func TestServesThroughFullStack(t *testing.T) {
	app := newApp(t)
	client := testutil.Serve(t, app.Handler())

	client.Get("/health").Expect(t, 200)
	spectest.Check(t, client.Get("/api/v1/feed").Expect(t, 200), "listFeed")
	spectest.Check(t, client.Get("/api/v1/instance/auth").Expect(t, 200), "getPublicAuthConfig")
	spectest.Check(t, client.Get("/api/v1/games").Expect(t, 200), "listGames")
	spectest.Check(t, client.Get("/api/v1/auth/session").Expect(t, 200), "getSession")
	spectest.Check(t, client.Get("/api/v1/setup").Expect(t, 200), "getSetupStatus")
	spectest.Check(t, client.Get("/api/v1/admin/config").Expect(t, 401), "getAdminConfig")
	if code := client.Get("/api/v1/nope").Expect(t, 404).ErrorCode(); code != "not_found" {
		t.Errorf("unknown API path: code %q", code)
	}
}

// ALLOY_ML_URL alone turns game identification on: the instance reports it
// and identifyGame reaches the classifier with the configured model.
func TestGameIdentificationFollowsEnvironment(t *testing.T) {
	var entries string
	classifier := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		entries = r.FormValue("entries")
		io.WriteString(w, `{"game-classification":{"modelName":"custom-model","framesProcessed":1,
			"isOutOfDistribution":true,"oodScore":-1,"predictions":[]}}`) //nolint:errcheck
	}))
	t.Cleanup(classifier.Close)

	identify := func(app *server.App) (enabled bool, res *testutil.Response) {
		t.Helper()
		client := testutil.Serve(t, app.Handler())
		var instance struct {
			GameIdentificationEnabled bool `json:"gameIdentificationEnabled"`
		}
		spectest.Check(t, client.Get("/api/v1/instance").Expect(t, 200), "getInstance").JSON(t, &instance)

		var body bytes.Buffer
		form := multipart.NewWriter(&body)
		header := textproto.MIMEHeader{}
		header.Set("Content-Disposition", multipart.FileContentDisposition("frames", "frame.png"))
		header.Set("Content-Type", "image/png")
		part, _ := form.CreatePart(header)
		// A PNG header declaring 16×16.
		part.Write([]byte("\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x10\x00\x00\x00\x10\x08\x02\x00\x00\x00")) //nolint:errcheck
		form.Close()
		user := testutil.CreateUser(t, app.DB, testutil.UserOptions{})
		return instance.GameIdentificationEnabled, client.As(testutil.SessionCookie(t, app.DB, user.ID)).
			Do("POST", "/api/v1/games/identify", &body, "Content-Type", form.FormDataContentType())
	}

	enabled, res := identify(newApp(t))
	if code := spectest.Check(t, res.Expect(t, 503), "identifyGame").ErrorCode(); enabled || code != "game_identification_disabled" {
		t.Fatalf("without ALLOY_ML_URL: enabled = %v, code %q", enabled, code)
	}

	enabled, res = identify(newAppWith(t, map[string]string{"ALLOY_ML_URL": classifier.URL + "/", "ALLOY_ML_MODEL": "custom-model"}))
	spectest.Check(t, res.Expect(t, 200), "identifyGame")
	var out struct {
		ModelName string `json:"modelName"`
	}
	res.JSON(t, &out)
	if !enabled || out.ModelName != "custom-model" || !bytes.Contains([]byte(entries), []byte(`"modelName":"custom-model"`)) {
		t.Fatalf("with ALLOY_ML_URL: enabled = %v, response %s, entries %s", enabled, res.Body, entries)
	}
}
