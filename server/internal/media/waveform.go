package media

import "context"

// ExtractWaveformAudio writes the owner editor's waveform track: the first
// audio stream as mono 22.05 kHz AAC at 32 kbps, faststart. Trims keep the
// same source, so it is generated once per source.
func (t *Tools) ExtractWaveformAudio(ctx context.Context, srcPath, outPath string, durationMs int64) error {
	return t.RunFFmpeg(ctx, FFmpegRun{
		Timeout: TranscodeTimeout(durationMs),
		Args: []string{
			"-i", srcPath,
			"-map", "0:a:0",
			"-vn",
			"-ac", "1",
			"-ar", "22050",
			"-c:a", "aac",
			"-b:a", "32k",
			"-movflags", "+faststart",
			outPath,
		},
	})
}
