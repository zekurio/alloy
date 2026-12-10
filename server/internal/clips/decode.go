package clips

import (
	"encoding/binary"
	"encoding/hex"
	"fmt"
	"math"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"
	"github.com/jackc/pgx/v5/pgconn"
	"github.com/jackc/pgx/v5/pgtype"

	"github.com/zekurio/alloy/server/internal/blurhash"
	"github.com/zekurio/alloy/server/internal/games"
	"github.com/zekurio/alloy/server/internal/httpx"
	"github.com/zekurio/alloy/server/internal/users"
)

// Clip rows are decoded from PostgreSQL's binary wire format by hand instead
// of through pgx's reflective Scan, which cost about 110 allocations per row:
// a scan plan for every array inside the renditions record, a fresh value
// for every nullable column and a string per text value. Here the strings
// of one row share one buffer and its nullable values one backing struct,
// so a row costs a handful of allocations.
//
// Every value is checked against the type and format the decoder expects
// as it is read, so a column list that drifts from the decoder fails the
// query instead of misreading it.

// binaryResults makes a query return every column in binary format, which
// the decoder requires.
var binaryResults = pgx.QueryResultFormats{pgx.BinaryFormatCode}

// rowStore backs the pointer fields of one Clip. The Clip keeps it alive;
// pointers into it are never reused for another row.
type rowStore struct {
	strs  [30]string
	i32s  [10]int32
	i64   int64
	times [2]httpx.Time
	game  games.Ref
}

// rowReader decodes the values of one result row in column order. The
// first failure is kept in err and every later read returns a zero value.
type rowReader struct {
	fields []pgconn.FieldDescription
	vals   [][]byte
	i      int
	err    error

	// arena holds the row's strings: a Builder only ever appends, so a
	// string sliced from String() stays valid and unchanged.
	arena      strings.Builder
	store      *rowStore
	nstr, ni32 int
}

// reset prepares the reader for the current row of rows.
func (r *rowReader) reset(rows pgx.Rows) {
	r.fields = rows.FieldDescriptions()
	r.vals = rows.RawValues()
	r.i = 0
	r.err = nil
	size := 0
	for _, v := range r.vals {
		size += len(v)
	}
	// Binary values carry length words, array headers and numbers that never
	// become text, which more than covers the 20 extra bytes of a formatted
	// UUID and the 16 of an asset version; a short estimate only costs a
	// regrow.
	r.arena = strings.Builder{}
	r.arena.Grow(size + 128)
	r.store = new(rowStore)
	r.nstr, r.ni32 = 0, 0
}

func (r *rowReader) failf(format string, args ...any) {
	if r.err == nil {
		r.err = fmt.Errorf("decode clip column %d: %s", r.i, fmt.Sprintf(format, args...))
	}
}

// value returns the next column's bytes, nil for NULL, after checking its
// type.
func (r *rowReader) value(oid uint32) []byte {
	if r.err != nil {
		return nil
	}
	if r.i >= len(r.vals) {
		r.failf("row has only %d columns", len(r.vals))
		return nil
	}
	f := &r.fields[r.i]
	if f.DataTypeOID != oid || f.Format != pgx.BinaryFormatCode {
		r.failf("%s is type %d format %d, want type %d binary", f.Name, f.DataTypeOID, f.Format, oid)
		return nil
	}
	v := r.vals[r.i]
	r.i++
	return v
}

// notNull returns the next column's bytes, failing on NULL.
func (r *rowReader) notNull(oid uint32) []byte {
	v := r.value(oid)
	if v == nil && r.err == nil {
		r.i--
		r.failf("unexpected null")
	}
	return v
}

func (r *rowReader) str(b []byte) string {
	if len(b) == 0 {
		return ""
	}
	start := r.arena.Len()
	r.arena.Write(b)
	return r.arena.String()[start:]
}

func (r *rowReader) strPtr(s string) *string {
	if r.nstr == len(r.store.strs) {
		p := new(string)
		*p = s
		return p
	}
	p := &r.store.strs[r.nstr]
	r.nstr++
	*p = s
	return p
}

func (r *rowReader) i32Ptr(n int32) *int32 {
	if r.ni32 == len(r.store.i32s) {
		p := new(int32)
		*p = n
		return p
	}
	p := &r.store.i32s[r.ni32]
	r.ni32++
	*p = n
	return p
}

func (r *rowReader) text() string { return r.str(r.notNull(pgtype.TextOID)) }

func (r *rowReader) textPtr() *string {
	v := r.value(pgtype.TextOID)
	if v == nil {
		return nil
	}
	return r.strPtr(r.str(v))
}

// textKey reads a nullable text column without copying it, for values the
// row only derives others from (an asset version from a storage key).
func (r *rowReader) textKey() []byte { return r.value(pgtype.TextOID) }

func (r *rowReader) uuidString(v []byte) string {
	if len(v) != 16 {
		r.failf("uuid of %d bytes", len(v))
		return ""
	}
	var buf [36]byte
	hex.Encode(buf[0:8], v[0:4])
	buf[8] = '-'
	hex.Encode(buf[9:13], v[4:6])
	buf[13] = '-'
	hex.Encode(buf[14:18], v[6:8])
	buf[18] = '-'
	hex.Encode(buf[19:23], v[8:10])
	buf[23] = '-'
	hex.Encode(buf[24:], v[10:16])
	return r.str(buf[:])
}

func (r *rowReader) uuid() string { return r.uuidString(r.notNull(pgtype.UUIDOID)) }

func (r *rowReader) uuidPtr() *string {
	v := r.value(pgtype.UUIDOID)
	if v == nil {
		return nil
	}
	return r.strPtr(r.uuidString(v))
}

func (r *rowReader) int4Of(v []byte) int32 {
	if len(v) != 4 {
		r.failf("int4 of %d bytes", len(v))
		return 0
	}
	return int32(binary.BigEndian.Uint32(v))
}

func (r *rowReader) int4() int32 { return r.int4Of(r.notNull(pgtype.Int4OID)) }

func (r *rowReader) int4Ptr() *int32 {
	v := r.value(pgtype.Int4OID)
	if v == nil {
		return nil
	}
	return r.i32Ptr(r.int4Of(v))
}

func (r *rowReader) int8Ptr() *int64 {
	v := r.value(pgtype.Int8OID)
	if v == nil {
		return nil
	}
	if len(v) != 8 {
		r.failf("int8 of %d bytes", len(v))
		return nil
	}
	r.store.i64 = int64(binary.BigEndian.Uint64(v))
	return &r.store.i64
}

func (r *rowReader) boolOf(v []byte) bool {
	if len(v) != 1 {
		r.failf("bool of %d bytes", len(v))
		return false
	}
	return v[0] != 0
}

func (r *rowReader) bool() bool { return r.boolOf(r.notNull(pgtype.BoolOID)) }

func (r *rowReader) float8() float64 {
	v := r.notNull(pgtype.Float8OID)
	if len(v) != 8 {
		r.failf("float8 of %d bytes", len(v))
		return 0
	}
	return math.Float64frombits(binary.BigEndian.Uint64(v))
}

// Seconds from the Unix epoch to PostgreSQL's, 2000-01-01.
const pgEpochUnix = 946684800

func (r *rowReader) timeOf(v []byte) time.Time {
	if len(v) != 8 {
		r.failf("timestamptz of %d bytes", len(v))
		return time.Time{}
	}
	us := int64(binary.BigEndian.Uint64(v))
	if us == math.MaxInt64 || us == math.MinInt64 {
		r.failf("infinite timestamptz")
		return time.Time{}
	}
	return time.Unix(pgEpochUnix+us/1e6, (us%1e6)*1e3).UTC()
}

func (r *rowReader) timestamptz() time.Time { return r.timeOf(r.notNull(pgtype.TimestamptzOID)) }

// timestamptzPtr reads a nullable instant into backing slot i.
func (r *rowReader) timestamptzPtr(i int) *httpx.Time {
	v := r.value(pgtype.TimestamptzOID)
	if v == nil {
		return nil
	}
	r.store.times[i] = httpx.Time(r.timeOf(v))
	return &r.store.times[i]
}

// version is AssetVersion of a storage key, stored in the row's arena.
func (r *rowReader) version(key []byte) string {
	v := assetVersion(key)
	return r.str(v[:])
}

func (r *rowReader) versionPtr(key []byte) *string {
	if key == nil {
		return nil
	}
	return r.strPtr(r.version(key))
}

// gameRef reads the game columns behind the left join: id, steamgriddb_id,
// source, name, slug, release_date, hero_url, hero_blur_hash, grid_url,
// grid_blur_hash, logo_url, icon_url. A clip without a game reads all NULLs
// and gets nil.
func (r *rowReader) gameRef() *games.Ref {
	id := r.value(pgtype.UUIDOID)
	if id == nil {
		for _, oid := range [...]uint32{
			pgtype.Int4OID, pgtype.TextOID, pgtype.TextOID, pgtype.TextOID, pgtype.TimestamptzOID,
			pgtype.TextOID, pgtype.TextOID, pgtype.TextOID, pgtype.TextOID, pgtype.TextOID, pgtype.TextOID,
		} {
			r.value(oid)
		}
		return nil
	}
	g := &r.store.game
	g.ID = r.uuidString(id)
	g.SteamGridDBID = r.int4Ptr()
	g.Source = r.text()
	g.Name = r.text()
	g.Slug = r.text()
	g.ReleaseDate = r.timestamptzPtr(1)
	g.HeroURL = r.textPtr()
	g.HeroBlurHash = blurhash.Normalize(r.textPtr())
	g.GridURL = r.textPtr()
	g.GridBlurHash = blurhash.Normalize(r.textPtr())
	g.LogoURL = r.textPtr()
	g.IconURL = r.textPtr()
	return g
}

// array walks the elements of a binary one-dimensional array.
type array struct {
	data []byte
	n    int
}

// openArray parses an array header. A NULL array reads as empty.
func (r *rowReader) openArray(v []byte, elemOID uint32) array {
	if v == nil || r.err != nil {
		return array{}
	}
	if len(v) < 12 {
		r.failf("array of %d bytes", len(v))
		return array{}
	}
	ndim := int32(binary.BigEndian.Uint32(v))
	if oid := binary.BigEndian.Uint32(v[8:]); oid != elemOID {
		r.failf("array of type %d, want %d", oid, elemOID)
		return array{}
	}
	if ndim == 0 {
		return array{}
	}
	if ndim != 1 || len(v) < 20 {
		r.failf("array of %d dimensions", ndim)
		return array{}
	}
	n := int32(binary.BigEndian.Uint32(v[12:]))
	if n < 0 {
		r.failf("array of %d elements", n)
		return array{}
	}
	return array{data: v[20:], n: int(n)}
}

// next returns the next element, nil for NULL.
func (r *rowReader) next(a *array) []byte {
	if r.err != nil {
		return nil
	}
	if len(a.data) < 4 {
		r.failf("truncated array")
		return nil
	}
	n := int32(binary.BigEndian.Uint32(a.data))
	a.data = a.data[4:]
	if n == -1 {
		return nil
	}
	if n < 0 || int(n) > len(a.data) {
		r.failf("array element of %d bytes", n)
		return nil
	}
	elem := a.data[:n:n]
	a.data = a.data[n:]
	return elem
}

// record splits a binary record into its fields (nil for NULL), checking
// each field's type.
func (r *rowReader) record(v []byte, out [][]byte, oids []uint32) {
	if r.err != nil {
		return
	}
	if len(v) < 4 || int(binary.BigEndian.Uint32(v)) != len(out) {
		r.failf("record does not have %d fields", len(out))
		return
	}
	p := v[4:]
	for i := range out {
		if len(p) < 8 {
			r.failf("truncated record")
			return
		}
		oid := binary.BigEndian.Uint32(p)
		n := int32(binary.BigEndian.Uint32(p[4:]))
		p = p[8:]
		if oid != oids[i] {
			r.failf("record field %d of type %d, want %d", i, oid, oids[i])
			return
		}
		if n == -1 {
			out[i] = nil
			continue
		}
		if n < 0 || int(n) > len(p) {
			r.failf("record field of %d bytes", n)
			return
		}
		out[i] = p[:n:n]
		p = p[n:]
	}
}

// textArray reads a text[] column whose elements are never NULL.
func (r *rowReader) textArray() []string {
	a := r.openArray(r.value(pgtype.TextArrayOID), pgtype.TextOID)
	out := make([]string, a.n)
	for i := range out {
		out[i] = r.str(r.next(&a))
	}
	return out
}

var renditionFieldOIDs = []uint32{
	pgtype.TextArrayOID, pgtype.BoolArrayOID, pgtype.Int4ArrayOID, pgtype.Int4ArrayOID,
	pgtype.Int4ArrayOID, pgtype.TextArrayOID, pgtype.TextArrayOID,
}

// renditions reads the record of parallel rendition arrays (name, is_og,
// height, width, fps, storage_key, codecs). A clip without renditions has
// a record of NULL arrays.
func (r *rowReader) renditions() []Rendition {
	var f [7][]byte
	r.record(r.value(pgtype.RecordOID), f[:], renditionFieldOIDs)
	names := r.openArray(f[0], pgtype.TextOID)
	og := r.openArray(f[1], pgtype.BoolOID)
	heights := r.openArray(f[2], pgtype.Int4OID)
	widths := r.openArray(f[3], pgtype.Int4OID)
	fps := r.openArray(f[4], pgtype.Int4OID)
	keys := r.openArray(f[5], pgtype.TextOID)
	codecs := r.openArray(f[6], pgtype.TextOID)
	n := names.n
	if og.n != n || heights.n != n || widths.n != n || fps.n != n || keys.n != n || codecs.n != n {
		r.failf("rendition arrays of different lengths")
		return []Rendition{}
	}
	out := make([]Rendition, n)
	for i := range out {
		key := r.next(&keys)
		out[i] = Rendition{
			Name:    r.str(r.next(&names)),
			og:      r.boolOf(r.next(&og)),
			Height:  r.int4Of(r.next(&heights)),
			Width:   r.int4Of(r.next(&widths)),
			FPS:     r.int4Of(r.next(&fps)),
			key:     r.str(key),
			Version: r.version(key),
			Codecs:  r.str(r.next(&codecs)),
		}
	}
	return out
}

var mentionFieldOIDs = []uint32{
	pgtype.UUIDArrayOID, pgtype.TextArrayOID, pgtype.TextArrayOID, pgtype.TextArrayOID,
}

// mentions reads the record of parallel mention arrays (id, username,
// display_name, image).
func (r *rowReader) mentions() []users.Summary {
	var f [4][]byte
	r.record(r.value(pgtype.RecordOID), f[:], mentionFieldOIDs)
	ids := r.openArray(f[0], pgtype.UUIDOID)
	names := r.openArray(f[1], pgtype.TextOID)
	displayNames := r.openArray(f[2], pgtype.TextOID)
	images := r.openArray(f[3], pgtype.TextOID)
	n := ids.n
	if names.n != n || displayNames.n != n || images.n != n {
		r.failf("mention arrays of different lengths")
		return []users.Summary{}
	}
	out := make([]users.Summary, n)
	for i := range out {
		out[i] = users.Summary{
			ID:       r.uuidString(r.next(&ids)),
			Username: r.str(r.next(&names)),
		}
		if v := r.next(&displayNames); v != nil {
			s := r.str(v)
			out[i].DisplayName = &s
		}
		if v := r.next(&images); v != nil {
			s := r.str(v)
			out[i].Image = &s
		}
	}
	return out
}
