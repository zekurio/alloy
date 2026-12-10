package storage

import (
	"errors"
	"io"
	"os"
	"strings"
	"testing"
	"testing/iotest"
)

func TestPartExpectedBytes(t *testing.T) {
	tests := []struct {
		part, size, max int64
		want            int64
		err             error
	}{
		{1, 4, 10, 4, nil},
		{2, 4, 10, 4, nil},
		{3, 4, 10, 2, nil},
		{4, 4, 10, 0, ErrPartOutOfRange},
		{1, 4, 4, 4, nil},
		{2, 4, 4, 0, ErrPartOutOfRange},
		{0, 4, 10, 0, ErrInvalidPartNumber},
		{-1, 4, 10, 0, ErrInvalidPartNumber},
		{1 << 62, UploadPartSize, 1 << 40, 0, ErrPartOutOfRange},
		{1, UploadPartSize, 1, 1, nil},
	}
	for _, tt := range tests {
		got, err := PartExpectedBytes(tt.part, tt.size, tt.max)
		if !errors.Is(err, tt.err) || got != tt.want {
			t.Errorf("PartExpectedBytes(%d, %d, %d) = %d, %v; want %d, %v", tt.part, tt.size, tt.max, got, err, tt.want, tt.err)
		}
	}
}

func readObject(t *testing.T, store *Store, key string) string {
	t.Helper()
	full, _ := store.Path(key)
	data, err := os.ReadFile(full)
	if err != nil {
		t.Fatalf("read %s: %v", key, err)
	}
	return string(data)
}

func TestUploadProtocol(t *testing.T) {
	store := newTestStore(t)
	key := "uploads/rec/attempt/source.mp4"
	const partSize, total = 4, 10 // parts of 4, 4, 2

	write := func(part int64, body string) error {
		_, err := store.WriteUploadPart(key, part, partSize, total, strings.NewReader(body))
		return err
	}

	// Wrong sizes are rejected and leave nothing staged for the part.
	if err := write(1, "abcde"); !errors.Is(err, ErrPartTooLarge) {
		t.Fatalf("oversized part: %v", err)
	}
	if err := write(1, "abc"); !errors.Is(err, ErrPartSizeMismatch) {
		t.Fatalf("short part: %v", err)
	}
	if err := write(3, "xyz"); !errors.Is(err, ErrPartTooLarge) {
		t.Fatalf("oversized last part: %v", err)
	}
	if err := write(4, "zz"); !errors.Is(err, ErrPartOutOfRange) {
		t.Fatalf("part past the end: %v", err)
	}
	if err := write(0, "abcd"); !errors.Is(err, ErrInvalidPartNumber) {
		t.Fatalf("part zero: %v", err)
	}
	full, _ := store.Path(key)
	entries, _ := os.ReadDir(full + ".parts")
	if len(entries) != 0 {
		t.Fatalf("rejected parts left files: %v", entries)
	}

	// A body that fails mid-stream is not staged either.
	if _, err := store.WriteUploadPart(key, 1, partSize, total,
		io.MultiReader(strings.NewReader("ab"), iotest.ErrReader(errors.New("reset")))); err == nil {
		t.Fatal("failed body accepted")
	}

	// Completing with a part missing fails and publishes nothing.
	if err := write(1, "AAAA"); err != nil {
		t.Fatal(err)
	}
	if err := write(3, "cc"); err != nil {
		t.Fatal(err)
	}
	if err := store.CompleteUpload(key, total, partSize); err == nil {
		t.Fatal("completed with part 2 missing")
	}
	if ok, _ := store.Exists(key); ok {
		t.Fatal("object published despite failed completion")
	}

	// A retried part replaces the earlier one.
	if err := write(1, "aaaa"); err != nil {
		t.Fatal(err)
	}
	if err := write(2, "bbbb"); err != nil {
		t.Fatal(err)
	}
	if err := store.CompleteUpload(key, total, partSize); err != nil {
		t.Fatal(err)
	}
	if got := readObject(t, store, key); got != "aaaabbbbcc" {
		t.Fatalf("joined object = %q", got)
	}
	if _, err := os.Stat(full + ".parts"); !os.IsNotExist(err) {
		t.Fatalf("parts not removed after completion: %v", err)
	}

	// A second completion finds the object in place.
	if err := store.CompleteUpload(key, total, partSize); !errors.Is(err, ErrUploadAlreadyCompleted) {
		t.Fatalf("repeated completion: %v", err)
	}
}

func TestCompleteRejectsWrongStagedSize(t *testing.T) {
	store := newTestStore(t)
	key := "uploads/r/a/source.mp4"
	if _, err := store.WriteUploadPart(key, 1, 4, 8, strings.NewReader("aaaa")); err != nil {
		t.Fatal(err)
	}
	if _, err := store.WriteUploadPart(key, 2, 4, 8, strings.NewReader("bbbb")); err != nil {
		t.Fatal(err)
	}
	// Completing with a different declared size than the parts were
	// written for: part 2 is expected to hold 2 bytes.
	if err := store.CompleteUpload(key, 6, 4); !errors.Is(err, ErrPartSizeMismatch) {
		t.Fatalf("complete with wrong size: %v", err)
	}
	if ok, _ := store.Exists(key); ok {
		t.Fatal("object published")
	}
	full, _ := store.Path(key)
	entries, _ := os.ReadDir(full + ".parts")
	for _, entry := range entries {
		if strings.HasSuffix(entry.Name(), ".tmp") {
			t.Fatalf("joined temp file left behind: %s", entry.Name())
		}
	}
}

func TestAbortUpload(t *testing.T) {
	store := newTestStore(t)
	key := "uploads/r/a/source.mp4"
	if _, err := store.WriteUploadPart(key, 1, 4, 8, strings.NewReader("aaaa")); err != nil {
		t.Fatal(err)
	}
	if err := store.AbortUpload(key); err != nil {
		t.Fatal(err)
	}
	full, _ := store.Path(key)
	if _, err := os.Stat(full + ".parts"); !os.IsNotExist(err) {
		t.Fatalf("parts survive abort: %v", err)
	}
	if err := store.AbortUpload(key); err != nil {
		t.Fatalf("aborting twice: %v", err)
	}
	if err := store.CompleteUpload(key, 8, 4); err == nil {
		t.Fatal("completed an aborted upload")
	}
}
