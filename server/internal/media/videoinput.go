package media

import (
	"errors"
	"os"
)

// Video sources come from users, and ffmpeg's format probing is a way in:
// left to guess, it reads a text file declared as video/mp4 as a DASH
// manifest, HLS playlist or concat script and follows the file references
// inside it, so another local file ends up in the uploader's published clip.
// The only video type the product accepts is video/mp4 (uploads.ContentTypeMP4,
// the contentType enum in api/openapi.yaml, ACCEPTED_CLIP_CONTENT_TYPES in the
// legacy contracts), and the media queue refuses any other, so every video
// input is opened with the ISO base media (MOV/MP4) demuxer forced:
//
//   - -f mov skips probing altogether;
//   - -format_whitelist mov makes any demuxer other than that one an error,
//     which also covers a demuxer opened from inside another;
//   - -protocol_whitelist file restricts every open, including nested ones
//     the demuxer makes, to local files;
//   - -enable_drefs 0 keeps the MOV demuxer from opening the external files a
//     track's data reference names (ffmpeg's default is already off; it is
//     spelled out so a build with another default cannot turn it on);
//   - the file: prefix makes the path a literal file name, so a name that
//     contains a colon is never read as a protocol.
//
// videoDemuxer is the short name ffmpeg matches against the whitelist; the
// demuxer's full name is "mov,mp4,m4a,3gp,3g2,mj2".
const videoDemuxer = "mov"

// ErrUnsupportedVideo rejects a video source that does not start like an
// ISO base media file. Its text becomes the clip's user-visible failure
// reason.
var ErrUnsupportedVideo = errors.New("The uploaded file is not an MP4 video")

// mp4LeadingBoxes are the box types an ISO base media or QuickTime file may
// open with: the file type box, or for files written before it existed, the
// movie, media data and padding boxes. Text formats (manifests, playlists,
// scripts) never parse as a valid box with one of these types.
var mp4LeadingBoxes = map[string]bool{
	"ftyp": true,
	"moov": true,
	"mdat": true,
	"free": true,
	"skip": true,
	"wide": true,
	"pnot": true,
}

// checkVideoContainer refuses a file whose first bytes are not a valid
// top-level box of an ISO base media file, before any child process sees
// it. The forced demuxer is the real guard; this gives a clear failure
// without starting ffmpeg.
func checkVideoContainer(path string) error {
	file, err := os.Open(path)
	if err != nil {
		return err
	}
	defer file.Close()
	info, err := file.Stat()
	if err != nil {
		return err
	}
	boxType, _, ok := readBoxHeader(file, 0, info.Size())
	if !ok || !mp4LeadingBoxes[boxType] {
		return ErrUnsupportedVideo
	}
	return nil
}

// videoInputArgs checks a video file and returns the ffmpeg or ffprobe input
// options that open it strictly as MOV/MP4. Options that apply to the input,
// such as a seek, go before them.
func videoInputArgs(path string) ([]string, error) {
	if err := checkVideoContainer(path); err != nil {
		return nil, err
	}
	return videoInput(path), nil
}

// videoInput is the input options of videoInputArgs without the file check,
// for argument builders that do not touch the file.
func videoInput(path string) []string {
	return []string{
		"-f", videoDemuxer,
		"-format_whitelist", videoDemuxer,
		"-protocol_whitelist", "file",
		"-enable_drefs", "0",
		"-i", "file:" + path,
	}
}
