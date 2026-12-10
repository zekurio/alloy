package media

import (
	"context"
	"encoding/binary"
	"io"
	"math"
	"os"
	"time"
)

type mp4Layout int

const (
	layoutUnknown mp4Layout = iota
	layoutStreamable
	layoutTrailingMoov
)

// faststartRemuxTimeout sizes the remux like a transcode of an hour of
// media: a packet copy is far faster than that, but a large file on slow
// storage still needs room.
var faststartRemuxTimeout = TranscodeTimeout(int64(time.Hour / time.Millisecond))

// readMP4Layout walks the top-level boxes to see whether the moov comes
// before the media data. Anything it cannot read is unknown.
func readMP4Layout(path string) mp4Layout {
	file, err := os.Open(path)
	if err != nil {
		return layoutUnknown
	}
	defer file.Close()
	info, err := file.Stat()
	if err != nil {
		return layoutUnknown
	}
	size := info.Size()
	var offset int64
	first := true
	mediaBeforeMoov := false
	for offset < size {
		boxType, boxSize, ok := readBoxHeader(file, offset, size)
		if !ok {
			return layoutUnknown
		}
		if first && boxType != "ftyp" {
			return layoutUnknown
		}
		first = false
		if boxType == "moov" {
			if mediaBeforeMoov {
				return layoutTrailingMoov
			}
			return layoutStreamable
		}
		if boxType == "mdat" || boxType == "moof" {
			mediaBeforeMoov = true
		}
		if boxSize == 0 {
			return layoutUnknown
		}
		offset += boxSize
	}
	return layoutUnknown
}

func readBoxHeader(r io.ReaderAt, offset, fileSize int64) (string, int64, bool) {
	var header [16]byte
	if _, err := r.ReadAt(header[:8], offset); err != nil {
		return "", 0, false
	}
	size32 := binary.BigEndian.Uint32(header[:4])
	boxType := string(header[4:8])
	switch {
	case size32 == 0:
		// A box that extends to the end of the file.
		return boxType, 0, true
	case size32 == 1:
		if _, err := r.ReadAt(header[8:16], offset+8); err != nil {
			return "", 0, false
		}
		large := binary.BigEndian.Uint64(header[8:16])
		if large > math.MaxInt64 || large < 16 || offset+int64(large) > fileSize {
			return "", 0, false
		}
		return boxType, int64(large), true
	case size32 < 8 || offset+int64(size32) > fileSize:
		return "", 0, false
	}
	return boxType, int64(size32), true
}

// FaststartPath normalises an ingested MP4 for progressive playback: when
// the moov trails the media data, it stream-copies the file to outPath with
// faststart and returns outPath; otherwise (already streamable, unknown
// layout, or not MP4) it returns srcPath untouched. Returning a file it
// cannot read is safe because every later step opens the source strictly as
// MOV/MP4 (see videoInputArgs).
func (t *Tools) FaststartPath(ctx context.Context, srcPath, outPath, contentType string) (string, error) {
	if contentType != "video/mp4" || readMP4Layout(srcPath) != layoutTrailingMoov {
		return srcPath, nil
	}
	input, err := videoInputArgs(srcPath)
	if err != nil {
		return "", err
	}
	err = t.RunFFmpeg(ctx, FFmpegRun{
		Timeout: faststartRemuxTimeout,
		Args: append(input,
			// ffmpeg's default selection keeps one stream per type. Map all
			// video and audio but leave out data/timecode streams MP4 may
			// refuse in a packet copy. Audio is optional, or a silent
			// recording would fail the remux.
			"-map", "0:v",
			"-map", "0:a?",
			"-c", "copy",
			"-movflags", "+faststart",
			outPath,
		),
	})
	if err != nil {
		return "", err
	}
	return outPath, nil
}
