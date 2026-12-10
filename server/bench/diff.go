package main

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"runtime/debug"
	"sort"
	"strconv"
	"strings"
	"sync"
	"time"
)

// The differential checker. Every probe sends one logical read to both
// servers, maps each answer to a normalised form, and records what still
// differs. diff_surfaces.go holds the probes and their mappings; this file
// holds the HTTP plumbing, the listing walker, the comparison and the report.

type diffTarget struct {
	name   string
	base   string
	client *http.Client
}

type reqSpec struct {
	Method  string
	Path    string
	Token   string
	Headers map[string]string
}

func (r reqSpec) String() string {
	var b strings.Builder
	method := r.Method
	if method == "" {
		method = http.MethodGet
	}
	b.WriteString(method + " " + r.Path)
	if r.Token != "" {
		b.WriteString(" [session " + tokenLabel(r.Token) + "]")
	}
	keys := make([]string, 0, len(r.Headers))
	for k := range r.Headers {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		b.WriteString(" [" + k + ": " + r.Headers[k] + "]")
	}
	return b.String()
}

// tokenLabel turns a seeded session token into the user it belongs to, so
// the report names viewers instead of secrets.
var tokenUsers = map[string]string{}

func tokenLabel(token string) string {
	if u, ok := tokenUsers[token]; ok {
		return u
	}
	return "?"
}

type exchange struct {
	Status int
	Header http.Header
	Body   []byte
}

func (t *diffTarget) do(ctx context.Context, r reqSpec) (exchange, error) {
	method := r.Method
	if method == "" {
		method = http.MethodGet
	}
	req, err := http.NewRequestWithContext(ctx, method, t.base+r.Path, nil)
	if err != nil {
		return exchange{}, err
	}
	req.Header.Set("User-Agent", "alloy-diff/1")
	if r.Token != "" {
		req.Header.Set("Cookie", "alloy_session="+r.Token)
	}
	for k, v := range r.Headers {
		req.Header.Set(k, v)
	}
	resp, err := t.client.Do(req)
	if err != nil {
		return exchange{}, err
	}
	defer resp.Body.Close()
	body, err := io.ReadAll(resp.Body)
	if err != nil {
		return exchange{}, err
	}
	return exchange{Status: resp.StatusCode, Header: resp.Header, Body: body}, nil
}

// finding is one difference. Group collapses identical differences (same
// surface, kind and field) across cases so a renamed field reports once.
type finding struct {
	Surface string `json:"surface"`
	Case    string `json:"case"`
	Kind    string `json:"kind"`
	Field   string `json:"field,omitempty"`
	NodeReq string `json:"node_request"`
	GoReq   string `json:"go_request"`
	Node    string `json:"node"`
	Go      string `json:"go"`
	// Intentional is set when a rule in knownDifferences matched, with
	// Stated telling whether the spec says so (then it is not reported as
	// a difference at all, only counted) or it is a judgement.
	Intentional string `json:"intentional,omitempty"`
	Stated      bool   `json:"stated,omitempty"`
}

type findingGroup struct {
	Surface     string    `json:"surface"`
	Kind        string    `json:"kind"`
	Field       string    `json:"field,omitempty"`
	Count       int       `json:"count"`
	Intentional string    `json:"intentional,omitempty"`
	Stated      bool      `json:"stated,omitempty"`
	Examples    []finding `json:"examples"`
}

type diffReport struct {
	GeneratedAt string         `json:"generated_at"`
	NodeURL     string         `json:"node_url"`
	GoURL       string         `json:"go_url"`
	Requests    map[string]int `json:"requests_per_surface"`
	Cases       map[string]int `json:"cases_per_surface"`
	Drift       []findingGroup `json:"drift"`
	Intentional []findingGroup `json:"intentional_unstated"`
	SpecStated  []findingGroup `json:"spec_stated"`
	Errors      []string       `json:"errors,omitempty"`
	Raw         []finding      `json:"-"`

	mu      sync.Mutex
	dump    string
	dumpSeq map[string]int
	only    map[string]bool
	known   []knownDiffRule
}

type checker struct {
	ctx    context.Context
	node   *diffTarget
	goT    *diffTarget
	report *diffReport
	data   seedData
	sess   sessionsData
	fx     fixtureMeta
}

func runDiff(ctx context.Context, args []string) error {
	fl := flag.NewFlagSet("diff", flag.ContinueOnError)
	nodeURL := fl.String("node-url", "", "legacy Node server base URL")
	goURL := fl.String("go-url", "", "Go server base URL")
	storage := fl.String("storage", "", "storage root written by seed and diff-prepare")
	out := fl.String("out", "", "report JSON path")
	only := fl.String("only", "", "comma-separated surfaces to check")
	dump := fl.String("dump", "", "directory to write every raw exchange to")
	strict := fl.Bool("strict", false, "also fail on differences judged intentional")
	if err := fl.Parse(args); err != nil {
		return err
	}
	if *nodeURL == "" || *goURL == "" || *storage == "" {
		return errors.New("diff needs --node-url, --go-url and --storage")
	}
	data, sess, err := loadRunInputs(*storage)
	if err != nil {
		return err
	}
	var fx fixtureMeta
	raw, err := os.ReadFile(filepath.Join(*storage, "diff-fixture.json"))
	if err != nil {
		return fmt.Errorf("read diff-fixture.json (run diff-prepare): %w", err)
	}
	if err := json.Unmarshal(raw, &fx); err != nil {
		return err
	}
	for i, tok := range sess.Tokens {
		tokenUsers[tok] = sess.Users[i]
	}
	tokenUsers[fx.DisabledToken] = fx.DisabledUser
	tokenUsers[fx.MixedToken] = fx.MixedCaseUser

	transport := &http.Transport{MaxIdleConnsPerHost: 16, DisableCompression: true}
	client := &http.Client{Transport: transport, Timeout: 30 * time.Second,
		CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
	rep := &diffReport{
		GeneratedAt: time.Now().UTC().Format(time.RFC3339),
		NodeURL:     *nodeURL,
		GoURL:       *goURL,
		Requests:    map[string]int{},
		Cases:       map[string]int{},
		dump:        *dump,
		dumpSeq:     map[string]int{},
		known:       knownDifferences(),
	}
	if *only != "" {
		rep.only = map[string]bool{}
		for _, s := range strings.Split(*only, ",") {
			rep.only[strings.TrimSpace(s)] = true
		}
	}
	if *dump != "" {
		if err := os.MkdirAll(*dump, 0o755); err != nil {
			return err
		}
	}
	c := &checker{
		ctx:    ctx,
		node:   &diffTarget{name: "node", base: strings.TrimRight(*nodeURL, "/"), client: client},
		goT:    &diffTarget{name: "go", base: strings.TrimRight(*goURL, "/"), client: client},
		report: rep,
		data:   data,
		sess:   sess,
		fx:     fx,
	}
	// The machine's agents share one memory cgroup; stay small.
	debug.SetMemoryLimit(96 << 20)
	started := time.Now()
	c.runSurfaces()
	rep.finish()
	if *out != "" {
		if err := writeJSON(*out, rep); err != nil {
			return err
		}
	}
	rep.print(os.Stdout, time.Since(started))
	if *out != "" {
		fmt.Printf("\nreport: %s\n", *out)
	}
	failing := len(rep.Drift) + len(rep.Errors)
	if *strict {
		failing += len(rep.Intentional)
	}
	if failing > 0 {
		return fmt.Errorf("%d unexplained difference group(s), %d error(s)", len(rep.Drift), len(rep.Errors))
	}
	return nil
}

func (r *diffReport) enabled(surface string) bool {
	return r.only == nil || r.only[surface]
}

func (r *diffReport) add(f finding) {
	r.mu.Lock()
	defer r.mu.Unlock()
	for _, rule := range r.known {
		if rule.match(f) {
			f.Intentional = rule.Reason
			f.Stated = rule.Stated
			break
		}
	}
	r.Raw = append(r.Raw, f)
}

func (r *diffReport) errorf(format string, args ...any) {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.Errors = append(r.Errors, fmt.Sprintf(format, args...))
}

func (r *diffReport) count(surface string, requests int) {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.Requests[surface] += requests
}

func (r *diffReport) countCase(surface string) {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.Cases[surface]++
}

func (r *diffReport) finish() {
	groups := map[string]*findingGroup{}
	var order []string
	for _, f := range r.Raw {
		key := f.Surface + "\x00" + f.Kind + "\x00" + f.Field + "\x00" + f.Intentional
		g, ok := groups[key]
		if !ok {
			g = &findingGroup{Surface: f.Surface, Kind: f.Kind, Field: f.Field, Intentional: f.Intentional, Stated: f.Stated}
			groups[key] = g
			order = append(order, key)
		}
		g.Count++
		if len(g.Examples) < 3 {
			g.Examples = append(g.Examples, f)
		}
	}
	r.Drift, r.Intentional, r.SpecStated = []findingGroup{}, []findingGroup{}, []findingGroup{}
	for _, key := range order {
		g := groups[key]
		switch {
		case g.Stated:
			r.SpecStated = append(r.SpecStated, *g)
		case g.Intentional != "":
			r.Intentional = append(r.Intentional, *g)
		default:
			r.Drift = append(r.Drift, *g)
		}
	}
	less := func(list []findingGroup) func(i, j int) bool {
		return func(i, j int) bool {
			if list[i].Surface != list[j].Surface {
				return list[i].Surface < list[j].Surface
			}
			if list[i].Kind != list[j].Kind {
				return list[i].Kind < list[j].Kind
			}
			return list[i].Field < list[j].Field
		}
	}
	sort.SliceStable(r.Drift, less(r.Drift))
	sort.SliceStable(r.Intentional, less(r.Intentional))
	sort.SliceStable(r.SpecStated, less(r.SpecStated))
}

func (r *diffReport) print(w io.Writer, elapsed time.Duration) {
	fmt.Fprintf(w, "\n== requests compared per surface (each request sent to both servers) ==\n")
	surfaces := make([]string, 0, len(r.Requests))
	total := 0
	for s, n := range r.Requests {
		surfaces = append(surfaces, s)
		total += n
	}
	sort.Strings(surfaces)
	for _, s := range surfaces {
		fmt.Fprintf(w, "  %-22s %6d requests  %4d cases\n", s, r.Requests[s], r.Cases[s])
	}
	fmt.Fprintf(w, "  %-22s %6d requests in %s\n", "total", total, elapsed.Round(time.Millisecond))

	printGroups := func(title string, list []findingGroup) {
		fmt.Fprintf(w, "\n== %s: %d group(s) ==\n", title, len(list))
		for _, g := range list {
			field := ""
			if g.Field != "" {
				field = " " + g.Field
			}
			fmt.Fprintf(w, "\n[%s] %s%s  (%d occurrence(s))\n", g.Surface, g.Kind, field, g.Count)
			if g.Intentional != "" {
				fmt.Fprintf(w, "  judged intentional: %s\n", g.Intentional)
			}
			for _, ex := range g.Examples {
				fmt.Fprintf(w, "  case: %s\n", ex.Case)
				fmt.Fprintf(w, "    node: %s\n      => %s\n", ex.NodeReq, truncate(ex.Node, 400))
				fmt.Fprintf(w, "    go:   %s\n      => %s\n", ex.GoReq, truncate(ex.Go, 400))
			}
		}
	}
	if len(r.SpecStated) > 0 {
		fmt.Fprintf(w, "\n== differences the spec states (not failures): %d group(s) ==\n", len(r.SpecStated))
		for _, g := range r.SpecStated {
			fmt.Fprintf(w, "  [%s] %s %s x%d: %s\n", g.Surface, g.Kind, g.Field, g.Count, g.Intentional)
		}
	}
	printGroups("differences judged intentional but not stated in the spec", r.Intentional)
	printGroups("UNEXPLAINED DIFFERENCES", r.Drift)
	if len(r.Errors) > 0 {
		fmt.Fprintf(w, "\n== errors: %d ==\n", len(r.Errors))
		for _, e := range r.Errors {
			fmt.Fprintf(w, "  %s\n", e)
		}
	}
}

// pair runs one request on both servers concurrently, so time-dependent
// answers (the recommended feed) see the same clock.
func (c *checker) pair(surface string, nr, gr reqSpec) (exchange, exchange, error) {
	var wg sync.WaitGroup
	var ne, ge exchange
	var nerr, gerr error
	wg.Add(2)
	go func() { defer wg.Done(); ne, nerr = c.node.do(c.ctx, nr) }()
	go func() { defer wg.Done(); ge, gerr = c.goT.do(c.ctx, gr) }()
	wg.Wait()
	c.report.count(surface, 1)
	c.dumpExchange(surface, "node", nr, ne)
	c.dumpExchange(surface, "go", gr, ge)
	if nerr != nil {
		return ne, ge, fmt.Errorf("node %s: %w", nr, nerr)
	}
	if gerr != nil {
		return ne, ge, fmt.Errorf("go %s: %w", gr, gerr)
	}
	return ne, ge, nil
}

func (c *checker) single(surface string, t *diffTarget, r reqSpec) (exchange, error) {
	ex, err := t.do(c.ctx, r)
	c.dumpExchange(surface, t.name, r, ex)
	return ex, err
}

func (c *checker) dumpExchange(surface, side string, r reqSpec, ex exchange) {
	if c.report.dump == "" {
		return
	}
	c.report.mu.Lock()
	c.report.dumpSeq[surface+side]++
	n := c.report.dumpSeq[surface+side]
	c.report.mu.Unlock()
	var b bytes.Buffer
	fmt.Fprintf(&b, "%s\n%d\n", r, ex.Status)
	keys := make([]string, 0, len(ex.Header))
	for k := range ex.Header {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		fmt.Fprintf(&b, "%s: %s\n", k, strings.Join(ex.Header[k], ", "))
	}
	b.WriteString("\n")
	if isTextual(ex.Header.Get("Content-Type")) {
		b.Write(ex.Body)
	} else {
		fmt.Fprintf(&b, "<%d bytes sha256 %s>", len(ex.Body), bodyHash(ex.Body))
	}
	name := filepath.Join(c.report.dump, fmt.Sprintf("%s-%04d-%s.txt", surface, n, side))
	_ = os.WriteFile(name, b.Bytes(), 0o644)
}

func isTextual(contentType string) bool {
	return strings.Contains(contentType, "json") || strings.HasPrefix(contentType, "text/")
}

func bodyHash(b []byte) string {
	sum := sha256.Sum256(b)
	return hex.EncodeToString(sum[:8])
}

func decodeJSON(body []byte) (any, error) {
	dec := json.NewDecoder(bytes.NewReader(body))
	dec.UseNumber()
	var v any
	if err := dec.Decode(&v); err != nil {
		return nil, err
	}
	return v, nil
}

func compact(v any) string {
	b, err := json.Marshal(v)
	if err != nil {
		return fmt.Sprint(v)
	}
	return string(b)
}

// ---- value comparison -----------------------------------------------------

type valueDiff struct {
	Path string // with [] for array indices, for grouping
	At   string // with concrete indices, for the example
	Node any
	Go   any
}

var rfc3339ish = regexp.MustCompile(`^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})$`)

// compareOpts tune diffValues for one surface.
type compareOpts struct {
	// Ignore lists normalised paths (".user.lastSeenAt") whose values are
	// not compared (time-of-request values).
	Ignore map[string]bool
	// TimeTolerance compares these timestamp paths within a window.
	TimeTolerance map[string]time.Duration
}

func diffValues(path, at string, a, b any, opts compareOpts, out *[]valueDiff) {
	if opts.Ignore[path] {
		return
	}
	switch av := a.(type) {
	case map[string]any:
		bv, ok := b.(map[string]any)
		if !ok {
			*out = append(*out, valueDiff{path, at, a, b})
			return
		}
		keys := map[string]bool{}
		for k := range av {
			keys[k] = true
		}
		for k := range bv {
			keys[k] = true
		}
		sorted := make([]string, 0, len(keys))
		for k := range keys {
			sorted = append(sorted, k)
		}
		sort.Strings(sorted)
		for _, k := range sorted {
			x, inA := av[k]
			y, inB := bv[k]
			p := path + "." + k
			if opts.Ignore[p] {
				continue
			}
			switch {
			case inA && !inB:
				*out = append(*out, valueDiff{p, at + "." + k, x, absent{}})
			case !inA && inB:
				*out = append(*out, valueDiff{p, at + "." + k, absent{}, y})
			default:
				diffValues(p, at+"."+k, x, y, opts, out)
			}
		}
	case []any:
		bv, ok := b.([]any)
		if !ok {
			*out = append(*out, valueDiff{path, at, a, b})
			return
		}
		if len(av) != len(bv) {
			*out = append(*out, valueDiff{path + ".length", at + ".length", len(av), len(bv)})
		}
		for i := 0; i < len(av) && i < len(bv); i++ {
			diffValues(path+"[]", at+"["+strconv.Itoa(i)+"]", av[i], bv[i], opts, out)
		}
	case string:
		bs, ok := b.(string)
		if !ok {
			*out = append(*out, valueDiff{path, at, a, b})
			return
		}
		if av == bs {
			return
		}
		if rfc3339ish.MatchString(av) && rfc3339ish.MatchString(bs) {
			ta, errA := time.Parse(time.RFC3339Nano, av)
			tb, errB := time.Parse(time.RFC3339Nano, bs)
			if errA == nil && errB == nil {
				if tol, ok := opts.TimeTolerance[path]; ok {
					d := ta.Sub(tb)
					if d < 0 {
						d = -d
					}
					if d <= tol {
						return
					}
				}
				if ta.Equal(tb) {
					*out = append(*out, valueDiff{path + " (timestamp format)", at, a, b})
					return
				}
			}
		}
		*out = append(*out, valueDiff{path, at, a, b})
	case json.Number:
		bn, ok := b.(json.Number)
		if !ok || !numbersEqual(av, bn) {
			*out = append(*out, valueDiff{path, at, a, b})
		}
	default:
		if compact(a) != compact(b) {
			*out = append(*out, valueDiff{path, at, a, b})
		}
	}
}

type absent struct{}

func (absent) MarshalJSON() ([]byte, error) { return []byte(`"<absent>"`), nil }

func numbersEqual(a, b json.Number) bool {
	if a == b {
		return true
	}
	fa, errA := a.Float64()
	fb, errB := b.Float64()
	return errA == nil && errB == nil && fa == fb
}

// ---- listing walker -------------------------------------------------------

type pageStyle int

const (
	// styleCursor: object body, items under ItemsKey, next cursor under
	// "nextCursor", passed back as ?cursor=.
	styleCursor pageStyle = iota
	// styleOffset: the body (or ItemsKey of it) is an array; the next page
	// is ?offset=<n>, and a short page ends the walk.
	styleOffset
	// styleSingle: one request, items under ItemsKey (or the bare array).
	styleSingle
)

type pager struct {
	Style    pageStyle
	ItemsKey string
	Limit    int
}

// Items stay raw JSON until compared: a full feed walk decoded into maps is
// tens of megabytes per side, and several walks run at once.
type walkResult struct {
	Pages       [][]json.RawMessage
	Requests    []reqSpec
	Status      int
	Body        []byte
	First       any // first page's decoded body, for top-level fields
	TrailingNil bool
	Err         error
}

func (c *checker) walk(surface string, t *diffTarget, base reqSpec, p pager) walkResult {
	var res walkResult
	cursor := ""
	offset := 0
	for page := 0; page < 400; page++ {
		r := base
		switch {
		case p.Style == styleCursor && cursor != "":
			r.Path = withQuery(base.Path, "cursor", cursor)
		case p.Style == styleOffset && offset > 0:
			r.Path = withQuery(base.Path, "offset", strconv.Itoa(offset))
		}
		ex, err := c.single(surface, t, r)
		res.Requests = append(res.Requests, r)
		if err != nil {
			res.Err = err
			return res
		}
		if page == 0 {
			res.Status = ex.Status
			res.Body = ex.Body
		}
		if page == 1 && res.Status == http.StatusOK {
			res.Body = nil
		}
		if ex.Status != http.StatusOK {
			if page > 0 {
				res.Err = fmt.Errorf("page %d of %s answered %d: %s", page, r, ex.Status, truncate(string(ex.Body), 300))
			}
			return res
		}
		if page == 0 {
			body, err := decodeJSON(ex.Body)
			if err != nil {
				res.Err = fmt.Errorf("%s: %w", r, err)
				return res
			}
			res.First = body
		}
		var items []json.RawMessage
		var next any
		if p.ItemsKey == "" {
			if err := json.Unmarshal(ex.Body, &items); err != nil {
				res.Err = fmt.Errorf("%s: expected array, got %s", r, truncate(string(ex.Body), 200))
				return res
			}
		} else {
			var obj map[string]json.RawMessage
			if err := json.Unmarshal(ex.Body, &obj); err != nil {
				res.Err = fmt.Errorf("%s: expected object, got %s", r, truncate(string(ex.Body), 200))
				return res
			}
			if err := json.Unmarshal(obj[p.ItemsKey], &items); err != nil || items == nil {
				res.Err = fmt.Errorf("%s: no %q array in %s", r, p.ItemsKey, truncate(string(ex.Body), 200))
				return res
			}
			if raw, ok := obj["nextCursor"]; ok {
				_ = json.Unmarshal(raw, &next)
			}
		}
		switch p.Style {
		case styleSingle:
			res.Pages = append(res.Pages, items)
			return res
		case styleOffset:
			if len(items) == 0 && page > 0 {
				res.TrailingNil = true
				return res
			}
			res.Pages = append(res.Pages, items)
			if len(items) < p.Limit {
				return res
			}
			offset += len(items)
		case styleCursor:
			if len(items) == 0 && page > 0 {
				res.TrailingNil = true
			} else {
				res.Pages = append(res.Pages, items)
			}
			s, ok := next.(string)
			if !ok || s == "" {
				return res
			}
			cursor = s
		}
	}
	res.Err = fmt.Errorf("%s: more than 400 pages", base)
	return res
}

func withQuery(path, key, value string) string {
	sep := "?"
	if strings.Contains(path, "?") {
		sep = "&"
	}
	return path + sep + key + "=" + urlQueryEscape(value)
}

func urlQueryEscape(s string) string {
	var b strings.Builder
	for i := 0; i < len(s); i++ {
		ch := s[i]
		if ch >= 'a' && ch <= 'z' || ch >= 'A' && ch <= 'Z' || ch >= '0' && ch <= '9' || ch == '-' || ch == '_' || ch == '.' || ch == '~' {
			b.WriteByte(ch)
		} else {
			fmt.Fprintf(&b, "%%%02X", ch)
		}
	}
	return b.String()
}

// listCase is one listing compared across both servers.
type listCase struct {
	Surface string
	Case    string
	Node    reqSpec
	Go      reqSpec
	NodeP   pager
	GoP     pager
	// ID extracts the identity of an item (default: its "id" field).
	ID func(item any) string
	// Tie returns the legacy ordering key; items with equal keys are
	// compared as a set, because the legacy query leaves their order to the
	// database. Nil means the order is fully specified.
	Tie func(item any) string
	// MapNode and MapGo turn one item into the normalised form.
	MapNode func(item any) any
	MapGo   func(item any) any
	// Top compares top-level fields of the first page body besides items
	// (e.g. total, clipCount): both mapped to a comparable value.
	TopNode func(body any) any
	TopGo   func(body any) any
	Opts    compareOpts
	// SamePages: both sides page with the same size, so page boundaries
	// must match too.
	SamePages bool
}

func itemID(item any) string {
	if m, ok := item.(map[string]any); ok {
		if id, ok := m["id"].(string); ok {
			return id
		}
	}
	if s, ok := item.(string); ok {
		return s
	}
	return compact(item)
}

func (c *checker) compareList(lc listCase) {
	if !c.report.enabled(lc.Surface) {
		return
	}
	c.report.countCase(lc.Surface)
	var nres, gres walkResult
	var wg sync.WaitGroup
	wg.Add(2)
	go func() { defer wg.Done(); nres = c.walk(lc.Surface, c.node, lc.Node, lc.NodeP) }()
	go func() { defer wg.Done(); gres = c.walk(lc.Surface, c.goT, lc.Go, lc.GoP) }()
	wg.Wait()
	c.report.count(lc.Surface, max(len(nres.Requests), len(gres.Requests)))
	nreq, greq := lc.Node.String(), lc.Go.String()
	base := finding{Surface: lc.Surface, Case: lc.Case, NodeReq: nreq, GoReq: greq}
	if nres.Err != nil || gres.Err != nil {
		f := base
		f.Kind = "walk-error"
		f.Node, f.Go = errString(nres.Err), errString(gres.Err)
		c.report.add(f)
		return
	}
	if nres.Status != gres.Status {
		f := base
		f.Kind = "status"
		f.Node = fmt.Sprintf("%d %s", nres.Status, truncate(string(nres.Body), 200))
		f.Go = fmt.Sprintf("%d %s", gres.Status, truncate(string(gres.Body), 200))
		c.report.add(f)
		return
	}
	if nres.Status != http.StatusOK {
		c.checkErrorEnvelope(base, gres.Status, gres.Body)
		return
	}
	if lc.TopNode != nil {
		var diffs []valueDiff
		diffValues("", "", lc.TopNode(nres.First), lc.TopGo(gres.First), lc.Opts, &diffs)
		for _, d := range diffs {
			f := base
			f.Kind = "field"
			f.Field = d.Path
			f.Node, f.Go = compact(d.Node), compact(d.Go)
			c.report.add(f)
		}
	}
	id := lc.ID
	if id == nil {
		id = itemID
	}
	type slim struct {
		id, tie string
		raw     json.RawMessage
	}
	flatten := func(pages [][]json.RawMessage) []slim {
		var out []slim
		for _, p := range pages {
			for _, raw := range p {
				v, err := decodeJSON(raw)
				if err != nil {
					v = string(raw)
				}
				it := slim{id: id(v), raw: raw}
				if lc.Tie != nil {
					it.tie = lc.Tie(v)
				}
				out = append(out, it)
			}
		}
		return out
	}
	nitems, gitems := flatten(nres.Pages), flatten(gres.Pages)
	order := func(items []slim) []string {
		ids := make([]string, len(items))
		ties := make([]string, len(items))
		for i, it := range items {
			ids[i], ties[i] = it.id, it.tie
		}
		return canonicalIDs(ids, ties)
	}
	c.compareOrder(base, order(nitems), order(gitems))

	if lc.SamePages {
		np, gp := pageSizes(nres.Pages), pageSizes(gres.Pages)
		if np != gp {
			f := base
			f.Kind = "page-boundaries"
			f.Node, f.Go = np, gp
			c.report.add(f)
		}
	}
	if gres.TrailingNil {
		f := base
		f.Kind = "empty-last-page"
		f.Node = fmt.Sprintf("%d pages", len(nres.Pages))
		f.Go = fmt.Sprintf("%d pages, then nextCursor led to an empty page", len(gres.Pages))
		c.report.add(f)
	}

	byID := map[string]json.RawMessage{}
	for _, it := range gitems {
		byID[it.id] = it.raw
	}
	for i, it := range nitems {
		graw, ok := byID[it.id]
		if !ok {
			continue
		}
		nv, err1 := decodeJSON(it.raw)
		gv, err2 := decodeJSON(graw)
		if err1 != nil || err2 != nil {
			continue
		}
		if lc.MapNode != nil {
			nv = lc.MapNode(nv)
		}
		if lc.MapGo != nil {
			gv = lc.MapGo(gv)
		}
		var diffs []valueDiff
		diffValues("", "", nv, gv, lc.Opts, &diffs)
		for _, d := range diffs {
			f := base
			f.Kind = "field"
			f.Field = d.Path
			f.Node = fmt.Sprintf("item %d (%s)%s = %s", i, it.id, d.At, compact(d.Node))
			f.Go = compact(d.Go)
			c.report.add(f)
		}
	}
}

func errString(err error) string {
	if err == nil {
		return "ok"
	}
	return err.Error()
}

func pageSizes(pages [][]json.RawMessage) string {
	parts := make([]string, len(pages))
	for i, p := range pages {
		parts[i] = strconv.Itoa(len(p))
	}
	return strings.Join(parts, ",")
}

// canonicalOrder returns the ids in order, with each run of equal tie keys
// sorted by id.
func canonicalOrder(items []any, id func(any) string, tie func(any) string) []string {
	ids := make([]string, len(items))
	var ties []string
	if tie != nil {
		ties = make([]string, len(items))
	}
	for i, it := range items {
		ids[i] = id(it)
		if tie != nil {
			ties[i] = tie(it)
		}
	}
	return canonicalIDs(ids, ties)
}

// canonicalIDs sorts each run of equal ties by id; nil ties keeps the order.
func canonicalIDs(ids, ties []string) []string {
	if ties == nil {
		return ids
	}
	start := 0
	for i := 1; i <= len(ids); i++ {
		if i == len(ids) || ties[i] != ties[start] {
			sort.Strings(ids[start:i])
			start = i
		}
	}
	return ids
}

func (c *checker) compareOrder(base finding, nids, gids []string) {
	nset := map[string]bool{}
	gset := map[string]bool{}
	for _, id := range nids {
		nset[id] = true
	}
	for _, id := range gids {
		gset[id] = true
	}
	var missing, extra []string
	for _, id := range nids {
		if !gset[id] {
			missing = append(missing, id)
		}
	}
	for _, id := range gids {
		if !nset[id] {
			extra = append(extra, id)
		}
	}
	if len(missing) > 0 || len(extra) > 0 {
		f := base
		f.Kind = "membership"
		f.Node = fmt.Sprintf("%d items; %d not in go: %s", len(nids), len(missing), sample(missing))
		f.Go = fmt.Sprintf("%d items; %d not in node: %s", len(gids), len(extra), sample(extra))
		c.report.add(f)
	}
	// Order among the common items.
	var nc, gc []string
	for _, id := range nids {
		if gset[id] {
			nc = append(nc, id)
		}
	}
	for _, id := range gids {
		if nset[id] {
			gc = append(gc, id)
		}
	}
	for i := range nc {
		if i < len(gc) && nc[i] != gc[i] {
			f := base
			f.Kind = "order"
			f.Node = fmt.Sprintf("first difference at common position %d: %s", i, sample(nc[i:]))
			f.Go = sample(gc[i:])
			c.report.add(f)
			break
		}
	}
}

func sample(ids []string) string {
	if len(ids) > 4 {
		return strings.Join(ids[:4], ", ") + fmt.Sprintf(", ... (+%d)", len(ids)-4)
	}
	return strings.Join(ids, ", ")
}

// checkErrorEnvelope verifies a v1 error body is {error:{code,message}}.
func (c *checker) checkErrorEnvelope(base finding, status int, body []byte) {
	if status < 400 || strings.HasPrefix(base.GoReq, "HEAD ") {
		return
	}
	v, err := decodeJSON(body)
	ok := err == nil
	if ok {
		obj, _ := v.(map[string]any)
		e, _ := obj["error"].(map[string]any)
		_, hasCode := e["code"].(string)
		_, hasMsg := e["message"].(string)
		ok = hasCode && hasMsg
	}
	if !ok {
		f := base
		f.Kind = "error-envelope"
		f.Node = "-"
		f.Go = fmt.Sprintf("%d %s", status, truncate(string(body), 200))
		c.report.add(f)
	}
}

// ---- single JSON reads, status probes and media ----------------------------

type objCase struct {
	Surface string
	Case    string
	Node    reqSpec
	Go      reqSpec
	MapNode func(body any) any
	MapGo   func(body any) any
	Opts    compareOpts
	// Headers lists response headers to compare (after Header mapping).
	Headers []string
}

func (c *checker) compareObject(oc objCase) {
	if !c.report.enabled(oc.Surface) {
		return
	}
	c.report.countCase(oc.Surface)
	ne, ge, err := c.pair(oc.Surface, oc.Node, oc.Go)
	base := finding{Surface: oc.Surface, Case: oc.Case, NodeReq: oc.Node.String(), GoReq: oc.Go.String()}
	if err != nil {
		c.report.errorf("%s %s: %v", oc.Surface, oc.Case, err)
		return
	}
	if ne.Status != ge.Status {
		f := base
		f.Kind = "status"
		f.Node = fmt.Sprintf("%d %s", ne.Status, truncate(string(ne.Body), 200))
		f.Go = fmt.Sprintf("%d %s", ge.Status, truncate(string(ge.Body), 200))
		c.report.add(f)
		return
	}
	c.compareHeaders(base, oc.Headers, ne, ge)
	if ge.Status >= 300 {
		c.checkErrorEnvelope(base, ge.Status, ge.Body)
		return
	}
	if ge.Status == http.StatusNoContent || ne.Status == http.StatusNoContent {
		return
	}
	nv, err1 := decodeJSON(ne.Body)
	gv, err2 := decodeJSON(ge.Body)
	if err1 != nil || err2 != nil {
		f := base
		f.Kind = "body"
		f.Node, f.Go = truncate(string(ne.Body), 200), truncate(string(ge.Body), 200)
		c.report.add(f)
		return
	}
	if oc.MapNode != nil {
		nv = oc.MapNode(nv)
	}
	if oc.MapGo != nil {
		gv = oc.MapGo(gv)
	}
	var diffs []valueDiff
	diffValues("", "", nv, gv, oc.Opts, &diffs)
	for _, d := range diffs {
		f := base
		f.Kind = "field"
		f.Field = d.Path
		f.Node = d.At + " = " + compact(d.Node)
		f.Go = compact(d.Go)
		c.report.add(f)
	}
}

func (c *checker) compareHeaders(base finding, names []string, ne, ge exchange) {
	for _, h := range names {
		nv := strings.Join(ne.Header.Values(h), ", ")
		gv := strings.Join(ge.Header.Values(h), ", ")
		if strings.EqualFold(h, "Set-Cookie") {
			nv, gv = normCookies(ne.Header.Values(h), true), normCookies(ge.Header.Values(h), false)
			if nv != gv {
				f := base
				f.Kind = "header"
				f.Field = h
				f.Node, f.Go = quoteEmpty(nv), quoteEmpty(gv)
				c.report.add(f)
			}
			continue
		}
		if normHeader(h, nv) != normHeader(h, gv) {
			f := base
			f.Kind = "header"
			f.Field = h
			f.Node, f.Go = quoteEmpty(nv), quoteEmpty(gv)
			c.report.add(f)
		}
	}
}

// normCookies renders Set-Cookie headers in a canonical form: sorted by name,
// attributes in a fixed order, Expires dropped (Max-Age decides). Two spec
// statements are applied to the legacy side: the reactivation cookie's Path
// is /api/v1/auth/reactivate (api/README.md cookie table), and a cleared
// cookie only needs the same name and Path with Max-Age=0, so HttpOnly and
// SameSite are not compared on clears.
func normCookies(values []string, legacy bool) string {
	var out []string
	for _, v := range values {
		ck, err := http.ParseSetCookie(v)
		if err != nil {
			out = append(out, "unparsable:"+v)
			continue
		}
		path := ck.Path
		if legacy && ck.Name == "alloy_account_reactivation" && path == "/api/auth/reactivate" {
			path = "/api/v1/auth/reactivate"
		}
		parts := []string{ck.Name + "=" + ck.Value, "Path=" + path}
		cleared := ck.MaxAge < 0
		if cleared {
			parts = append(parts, "Max-Age=0")
		} else if ck.MaxAge > 0 {
			parts = append(parts, "Max-Age="+strconv.Itoa(ck.MaxAge))
		}
		if ck.Secure {
			parts = append(parts, "Secure")
		}
		if !cleared {
			if ck.HttpOnly {
				parts = append(parts, "HttpOnly")
			}
			switch ck.SameSite {
			case http.SameSiteLaxMode:
				parts = append(parts, "SameSite=Lax")
			case http.SameSiteStrictMode:
				parts = append(parts, "SameSite=Strict")
			case http.SameSiteNoneMode:
				parts = append(parts, "SameSite=None")
			}
		}
		out = append(out, strings.Join(parts, "; "))
	}
	sort.Strings(out)
	return strings.Join(out, " | ")
}

func quoteEmpty(s string) string {
	if s == "" {
		return "<absent>"
	}
	return s
}

func normHeader(name, v string) string {
	switch strings.ToLower(name) {
	case "content-type":
		// "video/mp4" and "video/mp4; charset=..." are not the same, but
		// spacing and case around parameters are noise.
		return strings.ToLower(strings.ReplaceAll(v, " ", ""))
	case "cache-control", "vary":
		parts := strings.Split(strings.ToLower(v), ",")
		for i := range parts {
			parts[i] = strings.TrimSpace(parts[i])
		}
		sort.Strings(parts)
		return strings.Join(parts, ",")
	}
	return v
}

type mediaCase struct {
	Surface string
	Case    string
	Node    reqSpec
	Go      reqSpec
	Headers []string
}

var mediaHeaders = []string{"Content-Type", "Content-Length", "Content-Range", "ETag", "Cache-Control", "Accept-Ranges", "Last-Modified", "Content-Disposition", "Vary", "Access-Control-Allow-Origin", "Access-Control-Allow-Credentials"}

// compareMedia returns both statuses (0 when the request failed), so callers
// can skip the range and conditional matrix for a read both servers deny.
func (c *checker) compareMedia(mc mediaCase) (int, int) {
	if !c.report.enabled(mc.Surface) {
		return 0, 0
	}
	c.report.countCase(mc.Surface)
	ne, ge, err := c.pair(mc.Surface, mc.Node, mc.Go)
	base := finding{Surface: mc.Surface, Case: mc.Case, NodeReq: mc.Node.String(), GoReq: mc.Go.String()}
	if err != nil {
		c.report.errorf("%s %s: %v", mc.Surface, mc.Case, err)
		return 0, 0
	}
	if ne.Status != ge.Status {
		f := base
		f.Kind = "status"
		f.Node = fmt.Sprintf("%d %s", ne.Status, truncate(string(ne.Body), 200))
		f.Go = fmt.Sprintf("%d %s", ge.Status, truncate(string(ge.Body), 200))
		c.report.add(f)
		return ne.Status, ge.Status
	}
	headers := mc.Headers
	if headers == nil {
		headers = mediaHeaders
	}
	if ge.Status >= 400 {
		c.checkErrorEnvelope(base, ge.Status, ge.Body)
		// Error bodies differ by design ({error:{code,message}}); compare
		// only the headers that matter for errors.
		c.compareHeaders(base, []string{"Content-Range", "Cache-Control"}, ne, ge)
		return ne.Status, ge.Status
	}
	c.compareHeaders(base, headers, ne, ge)
	if !bytes.Equal(ne.Body, ge.Body) {
		f := base
		f.Kind = "body"
		f.Node = fmt.Sprintf("%d bytes sha256 %s", len(ne.Body), bodyHash(ne.Body))
		f.Go = fmt.Sprintf("%d bytes sha256 %s", len(ge.Body), bodyHash(ge.Body))
		c.report.add(f)
	}
	return ne.Status, ge.Status
}

type statusCase struct {
	Surface string
	Case    string
	Node    reqSpec
	Go      reqSpec
	// GoStatus overrides the expected Go status when the spec changes it
	// on purpose (e.g. 204 for a {success:true} body).
	GoStatus int
}

func (c *checker) compareStatus(sc statusCase) {
	if !c.report.enabled(sc.Surface) {
		return
	}
	c.report.countCase(sc.Surface)
	ne, ge, err := c.pair(sc.Surface, sc.Node, sc.Go)
	base := finding{Surface: sc.Surface, Case: sc.Case, NodeReq: sc.Node.String(), GoReq: sc.Go.String()}
	if err != nil {
		c.report.errorf("%s %s: %v", sc.Surface, sc.Case, err)
		return
	}
	want := ne.Status
	if sc.GoStatus != 0 && ne.Status < 300 {
		want = sc.GoStatus
	}
	if ge.Status != want {
		f := base
		f.Kind = "status"
		f.Node = fmt.Sprintf("%d %s", ne.Status, truncate(string(ne.Body), 200))
		f.Go = fmt.Sprintf("%d %s", ge.Status, truncate(string(ge.Body), 200))
		c.report.add(f)
		return
	}
	c.checkErrorEnvelope(base, ge.Status, ge.Body)
}
