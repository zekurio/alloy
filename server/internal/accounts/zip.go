package accounts

import (
	"encoding/binary"
	"hash"
	"hash/crc32"
	"io"
	"time"
)

// The archive layout the legacy server streamed: every entry stored
// (method 0) with general purpose flags 0x0808 (UTF-8 names, sizes in a data
// descriptor), a ZIP64 extra field in the local header with zero sizes, a
// ZIP64 data descriptor after the data, and ZIP64 central directory
// records, so neither entry sizes nor the archive size are bounded by
// 4 GiB and nothing has to be known before an entry's bytes are written.

const (
	zipVersion       = 45 // ZIP64
	zipFlags         = 0x0808
	zipUint16Max     = 0xffff
	zipUint32Max     = 0xffffffff
	zipCopyBufferLen = 32 << 10
)

type zipCentralEntry struct {
	name   string
	crc    uint32
	size   uint64
	offset uint64
}

// zipStream writes a stored-only ZIP64 archive to w as it goes, counting
// offsets itself so w needs no seeking.
type zipStream struct {
	w       io.Writer
	offset  uint64
	central []zipCentralEntry
	date    uint16
	time    uint16
	buf     []byte
	err     error
}

func newZipStream(w io.Writer) *zipStream {
	date, clock := dosDateTime(time.Now())
	return &zipStream{w: w, date: date, time: clock, buf: make([]byte, zipCopyBufferLen)}
}

// dosDateTime is the MS-DOS date and time of t in local time, clamped to
// 1980 as the format requires.
func dosDateTime(t time.Time) (date, clock uint16) {
	year := max(1980, t.Year())
	date = uint16((year-1980)<<9 | int(t.Month())<<5 | t.Day())
	clock = uint16(t.Hour()<<11 | t.Minute()<<5 | t.Second()/2)
	return date, clock
}

func (z *zipStream) write(p []byte) error {
	if z.err != nil {
		return z.err
	}
	n, err := z.w.Write(p)
	z.offset += uint64(n)
	z.err = err
	return err
}

func zip64Extra(values ...uint64) []byte {
	b := make([]byte, 4+8*len(values))
	binary.LittleEndian.PutUint16(b[0:], 0x0001)
	binary.LittleEndian.PutUint16(b[2:], uint16(8*len(values)))
	for i, v := range values {
		binary.LittleEndian.PutUint64(b[4+8*i:], v)
	}
	return b
}

// writeEntry writes one stored entry with the bytes of r.
func (z *zipStream) writeEntry(name string, r io.Reader) error {
	start := z.offset
	extra := zip64Extra(0, 0)
	header := make([]byte, 30, 30+len(name)+len(extra))
	le := binary.LittleEndian
	le.PutUint32(header[0:], 0x04034b50)
	le.PutUint16(header[4:], zipVersion)
	le.PutUint16(header[6:], zipFlags)
	le.PutUint16(header[8:], 0) // stored
	le.PutUint16(header[10:], z.time)
	le.PutUint16(header[12:], z.date)
	le.PutUint32(header[14:], 0) // CRC in the data descriptor
	le.PutUint32(header[18:], zipUint32Max)
	le.PutUint32(header[22:], zipUint32Max)
	le.PutUint16(header[26:], uint16(len(name)))
	le.PutUint16(header[28:], uint16(len(extra)))
	header = append(append(header, name...), extra...)
	if err := z.write(header); err != nil {
		return err
	}

	crc := crc32.NewIEEE()
	size, err := z.copyData(crc, r)
	if err != nil {
		return err
	}

	descriptor := make([]byte, 24)
	le.PutUint32(descriptor[0:], 0x08074b50)
	le.PutUint32(descriptor[4:], crc.Sum32())
	le.PutUint64(descriptor[8:], size)
	le.PutUint64(descriptor[16:], size)
	if err := z.write(descriptor); err != nil {
		return err
	}
	z.central = append(z.central, zipCentralEntry{name: name, crc: crc.Sum32(), size: size, offset: start})
	return nil
}

// copyData copies r to the archive through the stream's one buffer,
// hashing as it goes.
func (z *zipStream) copyData(crc hash.Hash32, r io.Reader) (uint64, error) {
	var size uint64
	for {
		n, readErr := r.Read(z.buf)
		if n > 0 {
			crc.Write(z.buf[:n]) //nolint:errcheck // hash writes never fail
			if err := z.write(z.buf[:n]); err != nil {
				return 0, err
			}
			size += uint64(n)
		}
		if readErr == io.EOF {
			return size, nil
		}
		if readErr != nil {
			z.err = readErr
			return 0, readErr
		}
	}
}

// close writes the central directory and the end records.
func (z *zipStream) close() error {
	le := binary.LittleEndian
	centralOffset := z.offset
	for _, entry := range z.central {
		extra := zip64Extra(entry.size, entry.size, entry.offset)
		header := make([]byte, 46, 46+len(entry.name)+len(extra))
		le.PutUint32(header[0:], 0x02014b50)
		le.PutUint16(header[4:], zipVersion)
		le.PutUint16(header[6:], zipVersion)
		le.PutUint16(header[8:], zipFlags)
		le.PutUint16(header[10:], 0)
		le.PutUint16(header[12:], z.time)
		le.PutUint16(header[14:], z.date)
		le.PutUint32(header[16:], entry.crc)
		le.PutUint32(header[20:], zipUint32Max)
		le.PutUint32(header[24:], zipUint32Max)
		le.PutUint16(header[28:], uint16(len(entry.name)))
		le.PutUint16(header[30:], uint16(len(extra)))
		le.PutUint32(header[42:], zipUint32Max)
		header = append(append(header, entry.name...), extra...)
		if err := z.write(header); err != nil {
			return err
		}
	}
	centralSize := z.offset - centralOffset
	count := uint64(len(z.central))

	zip64EndOffset := z.offset
	end64 := make([]byte, 56)
	le.PutUint32(end64[0:], 0x06064b50)
	le.PutUint64(end64[4:], 44)
	le.PutUint16(end64[12:], zipVersion)
	le.PutUint16(end64[14:], zipVersion)
	le.PutUint64(end64[24:], count)
	le.PutUint64(end64[32:], count)
	le.PutUint64(end64[40:], centralSize)
	le.PutUint64(end64[48:], centralOffset)

	locator := make([]byte, 20)
	le.PutUint32(locator[0:], 0x07064b50)
	le.PutUint64(locator[8:], zip64EndOffset)
	le.PutUint32(locator[16:], 1)

	end := make([]byte, 22)
	le.PutUint32(end[0:], 0x06054b50)
	le.PutUint16(end[8:], uint16(min(count, zipUint16Max)))
	le.PutUint16(end[10:], uint16(min(count, zipUint16Max)))
	le.PutUint32(end[12:], uint32(min(centralSize, zipUint32Max)))
	le.PutUint32(end[16:], uint32(min(centralOffset, zipUint32Max)))

	tail := append(append(end64, locator...), end...)
	return z.write(tail)
}
