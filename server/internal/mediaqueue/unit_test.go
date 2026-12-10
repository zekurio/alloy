package mediaqueue

import (
	"context"
	"testing"

	"github.com/jackc/pgx/v5"

	"github.com/zekurio/alloy/server/internal/media"
)

func mustTx(t *testing.T, f *fixture) pgx.Tx {
	t.Helper()
	tx, err := f.pool.Begin(context.Background())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = tx.Rollback(context.Background()) })
	return tx
}

func TestChooseAction(t *testing.T) {
	settings := media.DefaultSettings()
	facts := &media.FingerprintFacts{Height: 1080, SourceFPS: 60}
	fp := media.EncodeFingerprint(settings, *facts)
	one, two := 1, 2
	trim := int64(10)
	trimmed := &media.FingerprintFacts{Height: 1080, SourceFPS: 60, TrimStartMs: &trim, TrimEndMs: &trim}
	trimmedFP := media.EncodeFingerprint(settings, *trimmed)
	base := func() policyInput {
		return policyInput{status: "ready", facts: facts, encodeFingerprint: &fp, hasSource: true, hasThumbnail: true,
			settings: settings, retryFailuresGeneration: 1}
	}
	cases := []struct {
		name string
		edit func(*policyInput)
		want action
	}{
		{"current", func(*policyInput) {}, actionSkip},
		{"forced", func(in *policyInput) { in.force = true }, actionFull},
		{"not ready", func(in *policyInput) { in.status = "processing" }, actionFull},
		{"no facts", func(in *policyInput) { in.facts = nil }, actionFull},
		{"stale fingerprint", func(in *policyInput) { in.encodeFingerprint = ptr("x") }, actionFull},
		{"no fingerprint", func(in *policyInput) { in.encodeFingerprint = nil }, actionFull},
		{"failed this generation", func(in *policyInput) {
			in.encodeFingerprint = ptr("x")
			in.encodeFailedFingerprint = &fp
			in.encodeFailedGeneration = &one
		}, actionQuarantine},
		{"failed before the retry generation", func(in *policyInput) {
			in.encodeFingerprint = ptr("x")
			in.encodeFailedFingerprint = &fp
			in.encodeFailedGeneration = &one
			in.retryFailuresGeneration = 2
		}, actionFull},
		{"failed later generation", func(in *policyInput) {
			in.encodeFailedFingerprint = &fp
			in.encodeFailedGeneration = &two
		}, actionQuarantine},
		{"cut missing", func(in *policyInput) {
			in.facts = trimmed
			in.encodeFingerprint = &trimmedFP
		}, actionFull},
		{"cut stale", func(in *policyInput) { in.hasCut = true }, actionFull},
		{"thumbnail missing", func(in *policyInput) { in.hasThumbnail = false }, actionThumbnail},
		{"thumbnail failed", func(in *policyInput) { in.hasThumbnail = false; in.thumbnailFailed = true }, actionSkip},
		{"no source", func(in *policyInput) { in.hasThumbnail = false; in.hasSource = false }, actionSkip},
	}
	for _, tc := range cases {
		in := base()
		tc.edit(&in)
		if got := chooseAction(in); got != tc.want {
			t.Errorf("%s: got %s, want %s", tc.name, got, tc.want)
		}
	}
}

func TestProgress(t *testing.T) {
	ladder := []media.LadderStep{{Height: 1080, FPS: 60}, {Height: 720, FPS: 30}}
	var got []int
	p := newProgressTracker(ladder, func(pct int) { got = append(got, pct) })
	total := 1.8 + 1080*60 + 720*30
	p.complete(sourcePhaseCost)
	p.complete(posterPhaseCost)
	p.writeAt(1080*60, 0.5)
	p.complete(1080 * 60)
	p.writeAt(720*30, 2) // clamped to 1
	p.complete(720 * 30)
	p.complete(finalizePhaseCost)
	want := []int{
		int(1 / total * 100), int(1.4 / total * 100), int((1.4 + 1080*30) / total * 100),
		int((1.4 + 1080*60) / total * 100), 99, 99, 99,
	}
	if len(got) != len(want) {
		t.Fatalf("got %v, want %v", got, want)
	}
	for i := range want {
		if got[i] != want[i] {
			t.Fatalf("got %v, want %v", got, want)
		}
	}

	var written []int
	w := &progressWriter{
		commit:      func(pct int) (bool, error) { written = append(written, pct); return true, nil },
		onCommitted: func(int) {},
		onError:     func(error) {},
	}
	for _, pct := range []int{5, 3, 10, 50, 99, 99} {
		w.write(pct)
	}
	// 10 and 50 fall inside the two-second window; 99 always goes, once.
	if len(written) != 2 || written[0] != 5 || written[1] != 99 {
		t.Errorf("written = %v", written)
	}
}

func TestParseGeneration(t *testing.T) {
	cases := map[string]bool{
		`{"generation":3,"signature":"abc","retryFailuresGeneration":2}`:   true,
		`{"generation":0,"signature":"abc","retryFailuresGeneration":0}`:   false,
		`{"generation":1.5,"signature":"abc","retryFailuresGeneration":0}`: false,
		`{"generation":1,"signature":"","retryFailuresGeneration":0}`:      false,
		`{"generation":1,"signature":"a"}`:                                 false,
		`{"generation":1,"signature":"a","retryFailuresGeneration":-1}`:    false,
		`"nope"`: false,
	}
	for raw, want := range cases {
		if _, ok := parseGeneration([]byte(raw)); ok != want {
			t.Errorf("%s: ok = %v", raw, ok)
		}
	}
}

func TestRunScopedKeys(t *testing.T) {
	id := "0123abcd-0000-4000-8000-000000000000"
	run := "fedcba98-7654-4321-8000-000000000000"
	if got := RunScopedThumbKey(id, run); got != "01/23/"+id+"/thumb-fedcba987654.jpg" {
		t.Errorf("thumb key = %s", got)
	}
	if got := RunScopedRenditionKey(id, run, "720p"); got != "01/23/"+id+"/rendition-720p-fedcba987654.mp4" {
		t.Errorf("rendition key = %s", got)
	}
}
