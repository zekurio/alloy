package web

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"net/http"
	"os"
	"path/filepath"
	"strconv"
	"strings"
)

// Every file under /assets/ carries a content hash in its name, so it is
// cached forever; deploys reference new names through index.html, which
// stays no-cache.
const assetCacheControl = "public, max-age=31536000, immutable"

// The fixed files in the build root have no hash, so they get a day.
const staticCacheControl = "public, max-age=86400"

// staticFiles maps request paths to files in the build root. Nothing else in
// the root is served directly; other paths get the app shell.
var staticFiles = [...]struct{ route, file string }{
	{"/logo.png", "logo.png"},
	{"/logo.svg", "logo.svg"},
	// Square on purpose: iOS rounds touch icons itself and fills transparent
	// corners with black.
	{"/apple-touch-icon.png", "apple-touch-icon.png"},
	{"/favicon.ico", "logo.png"},
	{"/robots.txt", "robots.txt"},
}

// file is one servable file from the startup index. Header values are
// preallocated one-element slices with len == cap, assigned straight into the
// response header map: a later Add copies instead of writing into the shared
// array.
type file struct {
	cacheControl []string
	contentType  []string
	// precompressible files always vary on Accept-Encoding.
	precompressible bool
	identity        variant
	br, gzip        *variant
}

type variant struct {
	path          string
	contentLength []string
	encoding      []string // nil for identity
}

func headerValue(v string) []string { return []string{v}[:1:1] }

// contentType picks the Content-Type from a file name. It is the legacy
// table; .webmanifest is precompressible but has no entry, so it stays
// application/octet-stream.
func contentType(name string) string {
	switch {
	case strings.HasSuffix(name, ".html"):
		return "text/html; charset=utf-8"
	case strings.HasSuffix(name, ".css"):
		return "text/css; charset=utf-8"
	case strings.HasSuffix(name, ".js"), strings.HasSuffix(name, ".mjs"):
		return "text/javascript; charset=utf-8"
	case strings.HasSuffix(name, ".json"):
		return "application/json; charset=utf-8"
	case strings.HasSuffix(name, ".png"):
		return "image/png"
	case strings.HasSuffix(name, ".jpg"), strings.HasSuffix(name, ".jpeg"):
		return "image/jpeg"
	case strings.HasSuffix(name, ".svg"):
		return "image/svg+xml"
	case strings.HasSuffix(name, ".webp"):
		return "image/webp"
	case strings.HasSuffix(name, ".ico"):
		return "image/x-icon"
	case strings.HasSuffix(name, ".txt"):
		return "text/plain; charset=utf-8"
	case strings.HasSuffix(name, ".woff2"):
		return "font/woff2"
	case strings.HasSuffix(name, ".woff"):
		return "font/woff"
	}
	return "application/octet-stream"
}

// precompressible lists the extensions the web build writes .br and .gz
// variants for (the precompress plugin in packages/web/vite.config.ts).
func precompressible(name string) bool {
	for _, ext := range [...]string{".css", ".js", ".json", ".svg", ".txt", ".webmanifest"} {
		if strings.HasSuffix(name, ext) {
			return true
		}
	}
	return false
}

func newFile(path, name string, size int64, cacheControl string) *file {
	return &file{
		cacheControl:    headerValue(cacheControl),
		contentType:     headerValue(contentType(name)),
		precompressible: precompressible(name),
		identity:        variant{path: path, contentLength: headerValue(strconv.FormatInt(size, 10))},
	}
}

func (f *file) addVariants(sizes func(path string) (int64, bool)) {
	if !f.precompressible {
		return
	}
	if size, ok := sizes(f.identity.path + ".br"); ok {
		f.br = &variant{path: f.identity.path + ".br", contentLength: headerValue(strconv.FormatInt(size, 10)), encoding: headerValue("br")}
	}
	if size, ok := sizes(f.identity.path + ".gz"); ok {
		f.gzip = &variant{path: f.identity.path + ".gz", contentLength: headerValue(strconv.FormatInt(size, 10)), encoding: headerValue("gzip")}
	}
}

// indexAssets lists every regular file under <dist>/assets once, keyed by its
// request path ("/assets/..."). Requests are answered from this map alone, so
// no request input ever reaches a filesystem path, and nothing outside the
// directory can be named.
//
// A .br or .gz file next to a precompressible file is only a variant of it and
// is not served directly; a request for it gets the 404. Symlinks to regular
// files are followed, symlinked directories are not.
func indexAssets(dist string) (map[string]*file, error) {
	root := filepath.Join(dist, "assets")
	sizes := map[string]int64{}
	err := filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			if path == root && errors.Is(err, fs.ErrNotExist) {
				return fs.SkipAll
			}
			return err
		}
		if d.IsDir() {
			return nil
		}
		info, err := os.Stat(path)
		if err != nil {
			if errors.Is(err, fs.ErrNotExist) {
				return nil // dangling symlink
			}
			return err
		}
		if info.Mode().IsRegular() {
			sizes[path] = info.Size()
		}
		return nil
	})
	if err != nil {
		return nil, fmt.Errorf("index web assets: %w", err)
	}

	lookup := func(path string) (int64, bool) {
		size, ok := sizes[path]
		return size, ok
	}
	variants := map[string]bool{}
	for path := range sizes {
		if precompressible(path) {
			variants[path+".br"] = true
			variants[path+".gz"] = true
		}
	}
	files := make(map[string]*file, len(sizes))
	for path, size := range sizes {
		if variants[path] {
			continue
		}
		rel, err := filepath.Rel(dist, path)
		if err != nil {
			return nil, fmt.Errorf("index web assets: %w", err)
		}
		route := "/" + filepath.ToSlash(rel)
		f := newFile(path, route, size, assetCacheControl)
		f.addVariants(lookup)
		files[route] = f
	}
	return files, nil
}

// indexStatic resolves the fixed files. A missing one maps to nil, which
// answers 404 rather than the app shell.
func indexStatic(dist string) (map[string]*file, error) {
	stat := func(path string) (int64, bool) {
		info, err := os.Stat(path)
		if err != nil || !info.Mode().IsRegular() {
			return 0, false
		}
		return info.Size(), true
	}
	files := make(map[string]*file, len(staticFiles))
	for _, s := range staticFiles {
		path := filepath.Join(dist, s.file)
		size, ok := stat(path)
		if !ok {
			files[s.route] = nil
			continue
		}
		f := newFile(path, s.file, size, staticCacheControl)
		f.addVariants(stat)
		files[s.route] = f
	}
	return files, nil
}

// acceptedEncodings reports whether Accept-Encoding accepts br and gzip. It
// is the legacy parser: entries are split at ';', the coding compared
// case-insensitively, and an entry whose first q parameter is zero is
// refused. Any other q accepts; q-values do not rank, and '*' is not
// expanded.
func acceptedEncodings(header string) (br, gzip bool) {
	for header != "" {
		var entry string
		entry, header, _ = strings.Cut(header, ",")
		entry = strings.TrimSpace(entry)
		coding, params, _ := strings.Cut(entry, ";")
		isBr := strings.EqualFold(coding, "br")
		isGzip := !isBr && strings.EqualFold(coding, "gzip")
		if !isBr && !isGzip {
			continue
		}
		if refusedByQuality(params) {
			continue
		}
		br = br || isBr
		gzip = gzip || isGzip
	}
	return br, gzip
}

func refusedByQuality(params string) bool {
	for params != "" {
		var param string
		param, params, _ = strings.Cut(params, ";")
		param = strings.TrimSpace(param)
		if len(param) < 2 || (param[0] != 'q' && param[0] != 'Q') || param[1] != '=' {
			continue
		}
		// Number(""), like Number("0.0"), is zero in JavaScript.
		value := strings.TrimSpace(param[2:])
		if value == "" {
			return true
		}
		q, err := strconv.ParseFloat(value, 64)
		return err == nil && q == 0
	}
	return false
}

// serveFile answers a GET or HEAD for an indexed file. It does no ETag,
// Last-Modified, conditional or Range handling: the hashed names make them
// pointless, and http.ServeContent would add them.
func serveFile(w http.ResponseWriter, r *http.Request, f *file) error {
	v := &f.identity
	if f.precompressible && (f.br != nil || f.gzip != nil) {
		br, gzip := acceptedEncodings(r.Header.Get("Accept-Encoding"))
		switch {
		case br && f.br != nil:
			v = f.br
		case gzip && f.gzip != nil:
			v = f.gzip
		}
	}

	var body *os.File
	if r.Method != http.MethodHead {
		var err error
		body, err = os.Open(v.path)
		if err != nil {
			// Removed since startup: the same 404 as a file never indexed.
			if errors.Is(err, fs.ErrNotExist) {
				writeNotFound(w)
				return nil
			}
			return fmt.Errorf("open web asset: %w", err)
		}
		defer body.Close()
	}

	header := w.Header()
	if f.precompressible {
		// Caches must key on Accept-Encoding even when this client gets the
		// identity file, since the next one may get a variant.
		header.Add("Vary", "Accept-Encoding")
	}
	header["Content-Type"] = f.contentType
	header["Content-Length"] = v.contentLength
	header["Cache-Control"] = f.cacheControl
	if v.encoding != nil {
		header["Content-Encoding"] = v.encoding
	}
	w.WriteHeader(http.StatusOK)
	if body == nil {
		return nil
	}
	copyFile(w, body) //nolint:errcheck // the client went away; nothing to report
	return nil
}

// copyFile hands the *os.File itself to the writer's ReadFrom, which the httpx
// wrappers forward to net/http, so the kernel copies with sendfile (net/http
// writes the first 512 bytes itself, then calls sendfile for the rest).
// io.Copy would prefer the file's WriteTo and hide the *os.File behind a
// wrapper.
func copyFile(w io.Writer, f *os.File) (int64, error) {
	if rf, ok := w.(io.ReaderFrom); ok {
		return rf.ReadFrom(f)
	}
	return io.Copy(w, f)
}
