package ml

import (
	"context"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"reflect"
	"strings"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/httpx"
)

const validResponse = `{"game-classification":{
	"modelName":"alloy-game-v1","framesProcessed":2,"isOutOfDistribution":false,"oodScore":-7.42,
	"predictions":[
		{"slug":"counter-strike-2","name":"Counter-Strike 2","steamAppId":730,"score":0.942,"aliases":["CS2"]},
		{"slug":"minecraft","name":"Minecraft","steamAppId":null,"score":0.051,"aliases":[]}
	]}}`

// fake starts a stand-in for alloy-ml and returns a client for it.
func fake(t *testing.T, timeout time.Duration, handler http.HandlerFunc) *Client {
	t.Helper()
	server := httptest.NewServer(handler)
	t.Cleanup(server.Close)
	return NewClient(Options{URL: server.URL, Model: "alloy-game-v1", Timeout: timeout})
}

func respond(status int, body string) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		io.Copy(io.Discard, r.Body) //nolint:errcheck
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(status)
		io.WriteString(w, body) //nolint:errcheck
	}
}

var testFrames = []Frame{
	{Data: []byte("jpeg bytes"), ContentType: "image/jpeg"},
	{Data: []byte("png bytes"), ContentType: "image/png"},
	{Data: []byte("webp bytes"), ContentType: "image/webp"},
}

func int64p(v int64) *int64 { return &v }

func TestPredict(t *testing.T) {
	type upload struct{ name, contentType, data string }
	var gotPath, gotEntries string
	var gotLength int64
	var gotUploads []upload
	client := fake(t, 5*time.Second, func(w http.ResponseWriter, r *http.Request) {
		gotPath, gotLength = r.Method+" "+r.URL.Path, r.ContentLength
		if err := r.ParseMultipartForm(1 << 20); err != nil {
			t.Errorf("parse form: %v", err)
			return
		}
		gotEntries = r.FormValue("entries")
		for _, header := range r.MultipartForm.File["images"] {
			file, err := header.Open()
			if err != nil {
				t.Errorf("open upload: %v", err)
				return
			}
			data, _ := io.ReadAll(file)
			file.Close()
			gotUploads = append(gotUploads, upload{header.Filename, header.Header.Get("Content-Type"), string(data)})
		}
		io.WriteString(w, validResponse) //nolint:errcheck
	})

	got, err := client.Predict(context.Background(), testFrames)
	if err != nil {
		t.Fatalf("Predict: %v", err)
	}
	want := &Classification{
		ModelName: "alloy-game-v1",
		Predictions: []Prediction{
			{Slug: "counter-strike-2", Name: "Counter-Strike 2", SteamAppID: int64p(730), Score: 0.942, Aliases: []string{"CS2"}},
			{Slug: "minecraft", Name: "Minecraft", Score: 0.051, Aliases: []string{}},
		},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("classification = %+v, want %+v", got, want)
	}
	if gotPath != "POST /predict" {
		t.Errorf("request = %s", gotPath)
	}
	if gotLength <= 0 {
		t.Errorf("Content-Length = %d, want the body's size", gotLength)
	}
	const wantEntries = `{"game-classification":{"detection":{"modelName":"alloy-game-v1","options":{"topK":5,"minScore":0.05,"returnEmbedding":false}}}}`
	if gotEntries != wantEntries {
		t.Errorf("entries = %s\nwant      %s", gotEntries, wantEntries)
	}
	wantUploads := []upload{
		{"frame-1.jpg", "image/jpeg", "jpeg bytes"},
		{"frame-2.png", "image/png", "png bytes"},
		{"frame-3.webp", "image/webp", "webp bytes"},
	}
	if !reflect.DeepEqual(gotUploads, wantUploads) {
		t.Errorf("uploads = %+v, want %+v", gotUploads, wantUploads)
	}
}

func TestPredictOutOfDistribution(t *testing.T) {
	client := fake(t, 5*time.Second, respond(http.StatusOK, `{"game-classification":{
		"modelName":"m","framesProcessed":1,"isOutOfDistribution":true,"oodScore":-1.5,"predictions":[]}}`))
	got, err := client.Predict(context.Background(), testFrames[:1])
	if err != nil {
		t.Fatalf("Predict: %v", err)
	}
	if !got.IsOutOfDistribution || got.ModelName != "m" || len(got.Predictions) != 0 {
		t.Errorf("classification = %+v", got)
	}
}

// expectFailure checks that err is an *Error mapping to the given API error.
func expectFailure(t *testing.T, err error, status int, code, message string) *Error {
	t.Helper()
	var failure *Error
	if !errors.As(err, &failure) {
		t.Fatalf("error = %v, want an *Error", err)
	}
	api, ok := httpx.AsError(HTTPError(err))
	if !ok || api.Status != status || api.Code != code || !strings.Contains(api.Message, message) {
		t.Fatalf("API error = %+v, want %d %s %q (%v)", api, status, code, message, err)
	}
	return failure
}

func TestPredictStatusFailures(t *testing.T) {
	tests := []struct {
		status     int
		wantStatus int
		wantCode   string
	}{
		{http.StatusInternalServerError, 503, "upstream_unavailable"},
		{http.StatusServiceUnavailable, 503, "upstream_unavailable"},
		{http.StatusBadRequest, 502, "upstream_error"},
		{http.StatusNotFound, 502, "upstream_error"},
		{http.StatusUnprocessableEntity, 502, "upstream_error"},
	}
	for _, tt := range tests {
		t.Run(fmt.Sprint(tt.status), func(t *testing.T) {
			client := fake(t, 5*time.Second, respond(tt.status, `{"detail":"Model 'x' was not found."}`))
			_, err := client.Predict(context.Background(), testFrames)
			failure := expectFailure(t, err, tt.wantStatus, tt.wantCode, fmt.Sprintf("responded %d", tt.status))
			if failure.Status != tt.status {
				t.Errorf("Status = %d", failure.Status)
			}
			// The service's own explanation reaches the log, not the client.
			if !strings.Contains(err.Error(), "was not found") || strings.Contains(failure.Message, "was not found") {
				t.Errorf("error = %q, message = %q", err, failure.Message)
			}
		})
	}
}

func TestPredictDoesNotFollowRedirects(t *testing.T) {
	var followed bool
	client := fake(t, 5*time.Second, func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/elsewhere" {
			followed = true
			io.WriteString(w, validResponse) //nolint:errcheck
			return
		}
		http.Redirect(w, r, "/elsewhere", http.StatusTemporaryRedirect)
	})
	_, err := client.Predict(context.Background(), testFrames)
	expectFailure(t, err, 502, "upstream_error", "responded 307")
	if followed {
		t.Error("the redirect was followed")
	}
}

func TestPredictUnusableBodies(t *testing.T) {
	tests := []struct {
		name, body, message string
	}{
		{"not JSON", `<html>`, "invalid JSON"},
		{"truncated", `{"game-classification":{"modelName":"m"`, "invalid JSON"},
		{"trailing data", validResponse + `x`, "invalid JSON"},
		{"empty", ``, "invalid JSON"},
		{"array", `[]`, "unexpected response"},
		{"no task", `{}`, "unexpected response"},
		{"null task", `{"game-classification":null}`, "unexpected response"},
		{"missing modelName", `{"game-classification":{"framesProcessed":1,"isOutOfDistribution":false,"oodScore":0,"predictions":[]}}`, "unexpected response"},
		{"negative frames", `{"game-classification":{"modelName":"m","framesProcessed":-1,"isOutOfDistribution":false,"oodScore":0,"predictions":[]}}`, "unexpected response"},
		{"missing flag", `{"game-classification":{"modelName":"m","framesProcessed":1,"oodScore":0,"predictions":[]}}`, "unexpected response"},
		{"missing oodScore", `{"game-classification":{"modelName":"m","framesProcessed":1,"isOutOfDistribution":false,"predictions":[]}}`, "unexpected response"},
		{"missing predictions", `{"game-classification":{"modelName":"m","framesProcessed":1,"isOutOfDistribution":false,"oodScore":0}}`, "unexpected response"},
		{"predictions not a list", `{"game-classification":{"modelName":"m","framesProcessed":1,"isOutOfDistribution":false,"oodScore":0,"predictions":{}}}`, "unexpected response"},
		{"prediction without slug", `{"game-classification":{"modelName":"m","framesProcessed":1,"isOutOfDistribution":false,"oodScore":0,"predictions":[{"name":"A","steamAppId":1,"score":0.5}]}}`, "unexpected response"},
		{"prediction without name", `{"game-classification":{"modelName":"m","framesProcessed":1,"isOutOfDistribution":false,"oodScore":0,"predictions":[{"slug":"a","steamAppId":1,"score":0.5}]}}`, "unexpected response"},
		{"prediction without score", `{"game-classification":{"modelName":"m","framesProcessed":1,"isOutOfDistribution":false,"oodScore":0,"predictions":[{"slug":"a","name":"A","steamAppId":1}]}}`, "unexpected response"},
		{"score above 1", `{"game-classification":{"modelName":"m","framesProcessed":1,"isOutOfDistribution":false,"oodScore":0,"predictions":[{"slug":"a","name":"A","steamAppId":1,"score":1.5}]}}`, "unexpected response"},
		{"fractional app id", `{"game-classification":{"modelName":"m","framesProcessed":1,"isOutOfDistribution":false,"oodScore":0,"predictions":[{"slug":"a","name":"A","steamAppId":7.5,"score":0.5}]}}`, "unexpected response"},
		{"name not a string", `{"game-classification":{"modelName":"m","framesProcessed":1,"isOutOfDistribution":false,"oodScore":0,"predictions":[{"slug":"a","name":7,"steamAppId":1,"score":0.5}]}}`, "unexpected response"},
		{"too large", `{"game-classification":{"modelName":"` + strings.Repeat("m", maxResponseBytes) + `"}}`, "unexpected response"},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			client := fake(t, 5*time.Second, respond(http.StatusOK, tt.body))
			_, err := client.Predict(context.Background(), testFrames)
			expectFailure(t, err, 502, "upstream_error", tt.message)
		})
	}
}

// hang reads the request and then holds the response until the client
// gives up.
func hang(w http.ResponseWriter, r *http.Request) {
	io.Copy(io.Discard, r.Body) //nolint:errcheck
	select {
	case <-r.Context().Done():
	case <-time.After(10 * time.Second):
	}
}

func TestPredictTimeout(t *testing.T) {
	t.Run("no response", func(t *testing.T) {
		client := fake(t, 50*time.Millisecond, hang)
		_, err := client.Predict(context.Background(), testFrames)
		expectFailure(t, err, 503, "upstream_unavailable", "timed out")
	})
	t.Run("stalled body", func(t *testing.T) {
		client := fake(t, 50*time.Millisecond, func(w http.ResponseWriter, r *http.Request) {
			io.WriteString(w, validResponse[:40]) //nolint:errcheck
			w.(http.Flusher).Flush()
			hang(w, r)
		})
		_, err := client.Predict(context.Background(), testFrames)
		expectFailure(t, err, 503, "upstream_unavailable", "timed out")
	})
}

func TestPredictUnreachable(t *testing.T) {
	server := httptest.NewServer(http.NotFoundHandler())
	server.Close()
	client := NewClient(Options{URL: server.URL, Model: "m", Timeout: 5 * time.Second})
	_, err := client.Predict(context.Background(), testFrames)
	failure := expectFailure(t, err, 503, "upstream_unavailable", "is unavailable")
	if failure.Status != 0 {
		t.Errorf("Status = %d", failure.Status)
	}
}

// A caller that goes away must stay recognisable, so the router records a
// closed request instead of an upstream outage.
func TestPredictCancelled(t *testing.T) {
	started := make(chan struct{})
	client := fake(t, 5*time.Second, func(w http.ResponseWriter, r *http.Request) {
		close(started)
		hang(w, r)
	})
	ctx, cancel := context.WithCancel(context.Background())
	go func() {
		<-started
		cancel()
	}()
	_, err := client.Predict(ctx, testFrames)
	if !errors.Is(HTTPError(err), context.Canceled) {
		t.Fatalf("error = %v, want one wrapping context.Canceled", err)
	}
}

func TestPredictURL(t *testing.T) {
	for _, base := range []string{"http://ml.internal:3003", "http://ml.internal:3003/", "https://example.com/ml"} {
		got := NewClient(Options{URL: base}).predictURL
		if want := strings.TrimSuffix(base, "/") + "/predict"; got != want {
			t.Errorf("predict URL for %q = %q, want %q", base, got, want)
		}
	}
}
