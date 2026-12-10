package httpx

import (
	"bytes"
	"encoding/json"
	"errors"
	"math"
	"math/rand/v2"
	"net/http/httptest"
	"strconv"
	"testing"
	"time"
)

// stdJSON is what JSON wrote before JSONAppender: encoding/json with HTML
// escaping off, trailing newline included.
func stdJSON(t testing.TB, v any) []byte {
	t.Helper()
	var buf bytes.Buffer
	enc := json.NewEncoder(&buf)
	enc.SetEscapeHTML(false)
	if err := enc.Encode(v); err != nil {
		t.Fatal(err)
	}
	return buf.Bytes()
}

// awkwardStrings exercise every escaping rule.
var awkwardStrings = []string{
	"", "plain", `quote " and \ backslash`, "<script>&amp;</script>", "\x00\x01\x1f\x7f",
	"\b\f\n\r\t", "line\u2028sep\u2029para", "é ü 日本語 🎮", "\xff", "a\xc3", "\xed\xa0\x80",
	"\xf4\x90\x80\x80", "trailing \xe2\x80", "\u2027\u202a", "\ufffd", "/slash/",
}

func FuzzAppendJSONString(f *testing.F) {
	for _, s := range awkwardStrings {
		f.Add(s)
	}
	f.Fuzz(func(t *testing.T, s string) {
		want := stdJSON(t, s)
		got := append(AppendJSONString(nil, s), '\n')
		if !bytes.Equal(got, want) {
			t.Fatalf("AppendJSONString(%q) = %s, want %s", s, got, want)
		}
	})
}

func FuzzAppendJSONFloat(f *testing.F) {
	for _, v := range []float64{
		0, math.Copysign(0, -1), 1, -1, 0.1, 1e-6, 9.99999e-7, 1e-7, 1e20, 1e21, 123456789e15,
		math.MaxFloat64, math.SmallestNonzeroFloat64, math.MaxFloat32, math.SmallestNonzeroFloat32,
		0.000001234, 1.5e-10, 3.4028235e38,
	} {
		f.Add(v)
	}
	f.Fuzz(func(t *testing.T, v float64) {
		got, err := AppendJSONFloat(nil, v, 64)
		var buf bytes.Buffer
		wantErr := json.NewEncoder(&buf).Encode(v)
		if (err != nil) != (wantErr != nil) {
			t.Fatalf("AppendJSONFloat(%v) error %v, encoding/json %v", v, err, wantErr)
		}
		if err == nil && !bytes.Equal(append(got, '\n'), buf.Bytes()) {
			t.Fatalf("AppendJSONFloat(%v, 64) = %s, want %s", v, got, buf.Bytes())
		}
		f32 := float32(v)
		got, err = AppendJSONFloat(nil, float64(f32), 32)
		buf.Reset()
		wantErr = json.NewEncoder(&buf).Encode(f32)
		if (err != nil) != (wantErr != nil) {
			t.Fatalf("AppendJSONFloat(%v, 32) error %v, encoding/json %v", f32, err, wantErr)
		}
		if err == nil && !bytes.Equal(append(got, '\n'), buf.Bytes()) {
			t.Fatalf("AppendJSONFloat(%v, 32) = %s, want %s", f32, got, buf.Bytes())
		}
	})
}

func TestAppendJSONFloatRandom(t *testing.T) {
	r := rand.New(rand.NewPCG(1, 2))
	for range 100000 {
		v := math.Float64frombits(r.Uint64())
		if r.IntN(2) == 0 {
			v = r.NormFloat64() * math.Pow(10, float64(r.IntN(60)-30))
		}
		got, err := AppendJSONFloat(nil, v, 64)
		var buf bytes.Buffer
		wantErr := json.NewEncoder(&buf).Encode(v)
		if (err != nil) != (wantErr != nil) || (err == nil && !bytes.Equal(append(got, '\n'), buf.Bytes())) {
			t.Fatalf("AppendJSONFloat(%v) = %s, %v; want %s, %v", v, got, err, buf.Bytes(), wantErr)
		}
	}
}

func TestAppendJSONTime(t *testing.T) {
	for _, tm := range []time.Time{
		{}, time.Date(2026, 1, 31, 12, 0, 0, 123456789, time.UTC),
		time.Date(1999, 12, 31, 23, 59, 59, 999999999, time.FixedZone("x", -7*3600)),
		time.Date(12345, 1, 1, 0, 0, 0, 0, time.UTC),
	} {
		want := stdJSON(t, Time(tm))
		if got := append(AppendJSONTime(nil, Time(tm)), '\n'); !bytes.Equal(got, want) {
			t.Errorf("AppendJSONTime(%v) = %s, want %s", tm, got, want)
		}
	}
}

// fastItem appends its own JSON, deliberately different from what
// encoding/json would write, so tests can see which path ran.
type fastItem struct{ N int }

func (f *fastItem) AppendJSON(dst []byte) ([]byte, error) {
	if f.N < 0 {
		return dst, errors.New("negative")
	}
	return append(dst, `"fast"`...), nil
}

type slowItem struct {
	S string `json:"s"`
}

func TestPageAndItemsAppendJSON(t *testing.T) {
	next := "c<&>"
	cases := []struct {
		name string
		v    any
		want string
	}{
		{"fast page", NewPage([]fastItem{{1}, {2}}, next), `{"items":["fast","fast"],"nextCursor":"c<&>"}`},
		{"fast page last", NewPage([]fastItem{}, ""), `{"items":[],"nextCursor":null}`},
		{"fast nil items", Page[fastItem]{}, `{"items":null,"nextCursor":null}`},
		{"fast items", NewItems([]fastItem{{1}}), `{"items":["fast"]}`},
		{"fast nil list", Items[fastItem]{}, `{"items":null}`},
		{"slow page", NewPage([]slowItem{{"<a>"}}, next), `{"items":[{"s":"<a>"}],"nextCursor":"c<&>"}`},
		{"slow items", NewItems([]slowItem{{"x"}}), `{"items":[{"s":"x"}]}`},
		{"pointer elements", NewPage([]*fastItem{{1}}, ""), `{"items":[{"N":1}],"nextCursor":null}`},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			rec := httptest.NewRecorder()
			if err := OK(rec, c.v); err != nil {
				t.Fatal(err)
			}
			if got := rec.Body.String(); got != c.want+"\n" {
				t.Errorf("body %q, want %q", got, c.want+"\n")
			}
			if got := rec.Header().Get("Content-Length"); got != strconv.Itoa(len(c.want)+1) {
				t.Errorf("Content-Length %s", got)
			}
			got, err := AppendJSONValue([]byte("prefix"), c.v)
			if err != nil || string(got) != "prefix"+c.want {
				t.Errorf("AppendJSONValue = %q, %v", got, err)
			}
		})
	}

	// Pages of reflected elements still match encoding/json exactly.
	slow := NewPage([]slowItem{{"\u2028"}, {"\xff"}}, next)
	type plain Page[slowItem]
	if got, want := mustAppend(t, slow), stdJSON(t, plain(slow)); !bytes.Equal(append(got, '\n'), want) {
		t.Errorf("slow page %s, want %s", got, want)
	}
}

// Structs embedding an appender inherit AppendJSON by promotion; they must
// still encode all their fields, through encoding/json.
type pageWithTotal struct {
	Page[fastItem]
	Total int `json:"total"`
}

type embeddingItem struct {
	*fastItem
	Extra string `json:"extra"`
}

func TestEmbeddedAppenderUsesReflection(t *testing.T) {
	cases := []struct {
		name string
		v    any
		want string
	}{
		{"page with total", pageWithTotal{NewPage([]fastItem{{1}}, ""), 3}, `{"items":[{"N":1}],"nextCursor":null,"total":3}`},
		{"pointer to it", &pageWithTotal{NewPage([]fastItem{}, "c"), 0}, `{"items":[],"nextCursor":"c","total":0}`},
		{"embedding elements", NewItems([]embeddingItem{{&fastItem{2}, "x"}}), `{"items":[{"N":2,"extra":"x"}]}`},
	}
	for _, c := range cases {
		rec := httptest.NewRecorder()
		if err := OK(rec, c.v); err != nil {
			t.Fatal(err)
		}
		if got := rec.Body.String(); got != c.want+"\n" {
			t.Errorf("%s: body %q, want %q", c.name, got, c.want+"\n")
		}
		if got := mustAppend(t, c.v); string(got) != c.want {
			t.Errorf("%s: AppendJSONValue %q", c.name, got)
		}
	}
}

func TestJSONAppenderError(t *testing.T) {
	rec := httptest.NewRecorder()
	err := OK(rec, NewPage([]fastItem{{1}, {-1}}, ""))
	if err == nil || rec.Body.Len() != 0 || rec.Code != 200 || rec.Header().Get("Content-Type") != "" {
		t.Fatalf("err %v, wrote %d %q", err, rec.Code, rec.Body.String())
	}
	got, err := AppendJSONValue([]byte("keep"), NewItems([]fastItem{{-1}}))
	if err == nil || string(got) != "keep" {
		t.Fatalf("AppendJSONValue = %q, %v", got, err)
	}
}

func TestJSONReflectedUnchanged(t *testing.T) {
	name := "<b>&"
	now := Time(time.Date(2026, 1, 31, 12, 0, 0, 123e6, time.UTC))
	body := benchBody{ID: "x", Username: "u\u2029", DisplayName: &name, CreatedAt: now, LastSeenAt: &now}
	rec := httptest.NewRecorder()
	if err := OK(rec, body); err != nil {
		t.Fatal(err)
	}
	if want := stdJSON(t, body); !bytes.Equal(rec.Body.Bytes(), want) {
		t.Errorf("body %s, want %s", rec.Body.Bytes(), want)
	}
	if got := mustAppend(t, body); string(got)+"\n" != rec.Body.String() {
		t.Errorf("AppendJSONValue %s", got)
	}
}

func mustAppend(t *testing.T, v any) []byte {
	t.Helper()
	out, err := AppendJSONValue(nil, v)
	if err != nil {
		t.Fatal(err)
	}
	return out
}

func BenchmarkAppendJSONString(b *testing.B) {
	s := "A perfectly ordinary clip title, with nothing to escape at all"
	buf := make([]byte, 0, 256)
	b.SetBytes(int64(len(s)))
	for b.Loop() {
		buf = AppendJSONString(buf[:0], s)
	}
}
