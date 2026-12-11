// Package ml calls alloy-ml, the game classifier behind upload-time game
// identification. The contract is section 4 of machine-learning/SPEC.md.
package ml

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"mime/multipart"
	"net"
	"net/http"
	"net/textproto"
	"strconv"
	"strings"
	"time"

	"github.com/zekurio/alloy/server/internal/httpx"
)

const (
	predictTopK     = 5
	predictMinScore = 0.05
	// An answer with predictTopK predictions is a few KiB; the limit only
	// keeps a misbehaving service from filling memory.
	maxResponseBytes = 1 << 20
	// How much of an error response is kept for the log.
	maxErrorDetailBytes = 512
)

// Error is a failed alloy-ml call. Message is safe to show a client; the
// cause carries the detail for the log.
type Error struct {
	Message string
	// Status is the HTTP status of the response the failure came from, or 0
	// when there was no usable response (network failure, timeout).
	Status int
	// Unavailable marks failures that mean "the classifier cannot be used
	// right now" (503) rather than "it answered something unusable" (502).
	Unavailable bool
	cause       error
}

func (e *Error) Error() string {
	if e.cause != nil {
		return e.Message + ": " + e.cause.Error()
	}
	return e.Message
}

func (e *Error) Unwrap() error { return e.cause }

// HTTPError is the API error a handler returns for this failure:
// 503 upstream_unavailable or 502 upstream_error.
func (e *Error) HTTPError() *httpx.Error {
	if e.Unavailable {
		return httpx.NewError(http.StatusServiceUnavailable, "upstream_unavailable", e.Message).WithCause(e.cause)
	}
	return httpx.NewError(http.StatusBadGateway, "upstream_error", e.Message).WithCause(e.cause)
}

// HTTPError maps err to its API error when it is an alloy-ml failure and
// returns it unchanged otherwise.
func HTTPError(err error) error {
	var upstream *Error
	if errors.As(err, &upstream) {
		return upstream.HTTPError()
	}
	return err
}

// newError classifies a failure. No response and a 5xx are outages from the
// caller's point of view; anything else the service answered is an upstream
// error.
func newError(status int, cause error, message string) *Error {
	return &Error{Message: message, Status: status, Unavailable: status == 0 || status >= 500, cause: cause}
}

// Frame is one image of the clip to classify.
type Frame struct {
	Data []byte
	// ContentType is image/jpeg, image/png or image/webp.
	ContentType string
}

// Prediction is one game the classifier recognises in the frames.
type Prediction struct {
	// Slug is the model's label, unique within the model.
	Slug string
	Name string
	// SteamAppID is nil for games that are not on Steam.
	SteamAppID *int64
	// Score is the calibrated probability, 0 to 1.
	Score   float64
	Aliases []string
}

// Classification is the classifier's answer for one set of frames.
type Classification struct {
	ModelName string
	// IsOutOfDistribution is set when the frames look like none of the games
	// the model knows.
	IsOutOfDistribution bool
	// Predictions are ordered best first.
	Predictions []Prediction
}

// Options configures a Client.
type Options struct {
	// URL is the service's base URL without a trailing slash.
	URL string
	// Model is the model name sent with each request.
	Model string
	// Timeout bounds one request, from connecting to the end of the body.
	Timeout time.Duration
	// HTTPClient replaces the default client.
	HTTPClient *http.Client
}

// Client calls one alloy-ml service. It is safe for concurrent use.
type Client struct {
	predictURL string
	model      string
	timeout    time.Duration
	http       *http.Client
}

// NewClient builds a client.
func NewClient(opts Options) *Client {
	if opts.HTTPClient == nil {
		opts.HTTPClient = &http.Client{
			// A redirect is not part of the contract, and following one
			// would send the frames to wherever it points.
			CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
		}
	}
	return &Client{
		predictURL: strings.TrimRight(opts.URL, "/") + "/predict",
		model:      opts.Model,
		timeout:    opts.Timeout,
		http:       opts.HTTPClient,
	}
}

// Predict classifies frames as one clip: the service averages over them.
// Every failure is an *Error.
func (c *Client) Predict(ctx context.Context, frames []Frame) (*Classification, error) {
	ctx, cancel := context.WithTimeout(ctx, c.timeout)
	defer cancel()

	body := c.predictBody(frames)
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, c.predictURL, body.reader())
	if err != nil {
		return nil, newError(0, err, "Game identification service is unavailable")
	}
	req.ContentLength = body.size
	// The frames are held in memory, so the transport may replay the body
	// when a kept-alive connection turns out to be closed.
	req.GetBody = func() (io.ReadCloser, error) { return body.reader(), nil }
	req.Header.Set("Content-Type", body.contentType)
	req.Header.Set("Accept", "application/json")

	res, err := c.http.Do(req)
	if err != nil {
		if isTimeout(err) {
			return nil, newError(0, err, "Game identification service timed out")
		}
		return nil, newError(0, err, "Game identification service is unavailable")
	}
	defer res.Body.Close()

	if res.StatusCode < 200 || res.StatusCode > 299 {
		detail, _ := io.ReadAll(io.LimitReader(res.Body, maxErrorDetailBytes))
		var cause error
		if text := strings.TrimSpace(string(detail)); text != "" {
			cause = errors.New(text)
		}
		return nil, newError(res.StatusCode, cause, "Game identification service responded "+strconv.Itoa(res.StatusCode))
	}

	data, err := io.ReadAll(io.LimitReader(res.Body, maxResponseBytes+1))
	switch {
	case err != nil && isTimeout(err):
		// A stalled body is a timeout like a stalled connect.
		return nil, newError(0, err, "Game identification service timed out")
	case err != nil:
		return nil, newError(0, err, "Game identification service is unavailable")
	case len(data) > maxResponseBytes:
		return nil, newError(res.StatusCode, errors.New("response exceeds the size limit"),
			"Game identification service returned an unexpected response")
	}

	var decoded predictResponse
	if err := json.Unmarshal(data, &decoded); err != nil {
		var typeErr *json.UnmarshalTypeError
		if errors.As(err, &typeErr) {
			return nil, newError(res.StatusCode, err, "Game identification service returned an unexpected response")
		}
		return nil, newError(res.StatusCode, err, "Game identification service returned invalid JSON")
	}
	classification, err := decoded.classification()
	if err != nil {
		return nil, newError(res.StatusCode, err, "Game identification service returned an unexpected response")
	}
	return classification, nil
}

// requestBody is a multipart body kept as the byte slices it is made of, so
// the frames are sent without being copied into one buffer.
type requestBody struct {
	segments    [][]byte
	size        int64
	contentType string
}

func (b *requestBody) reader() io.ReadCloser {
	readers := make([]io.Reader, len(b.segments))
	for i, segment := range b.segments {
		readers[i] = bytes.NewReader(segment)
	}
	return io.NopCloser(io.MultiReader(readers...))
}

func (b *requestBody) add(segment []byte) {
	b.segments = append(b.segments, segment)
	b.size += int64(len(segment))
}

// predictBody builds the form: the `entries` JSON, then every frame under
// `images`.
func (c *Client) predictBody(frames []Frame) *requestBody {
	type options struct {
		TopK            int     `json:"topK"`
		MinScore        float64 `json:"minScore"`
		ReturnEmbedding bool    `json:"returnEmbedding"`
	}
	type detection struct {
		ModelName string  `json:"modelName"`
		Options   options `json:"options"`
	}
	type task struct {
		Detection detection `json:"detection"`
	}
	entries, _ := json.Marshal(map[string]task{"game-classification": {Detection: detection{
		ModelName: c.model,
		Options:   options{TopK: predictTopK, MinScore: predictMinScore},
	}}})

	// Writes to a bytes.Buffer cannot fail, so the writer's errors are not
	// checked. The buffer is cut after each part header and the frame's own
	// bytes take the place of the part body.
	var buf bytes.Buffer
	form := multipart.NewWriter(&buf)
	body := &requestBody{contentType: form.FormDataContentType()}
	form.WriteField("entries", string(entries)) //nolint:errcheck
	for i, frame := range frames {
		header := textproto.MIMEHeader{}
		header.Set("Content-Disposition", multipart.FileContentDisposition("images", frameName(i, frame.ContentType)))
		header.Set("Content-Type", frame.ContentType)
		form.CreatePart(header) //nolint:errcheck
		body.add(bytes.Clone(buf.Bytes()))
		body.add(frame.Data)
		buf.Reset()
	}
	form.Close() //nolint:errcheck
	body.add(buf.Bytes())
	return body
}

// frameName gives a frame a file name; without one the service does not
// read the part as a file.
func frameName(index int, contentType string) string {
	extension := ".jpg"
	switch contentType {
	case "image/png":
		extension = ".png"
	case "image/webp":
		extension = ".webp"
	}
	return "frame-" + strconv.Itoa(index+1) + extension
}

// Wire shapes of the /predict response. Pointers tell a missing field from
// a zero value.

type predictResponse struct {
	GameClassification *classificationJSON `json:"game-classification"`
}

type classificationJSON struct {
	ModelName           *string           `json:"modelName"`
	FramesProcessed     *int64            `json:"framesProcessed"`
	IsOutOfDistribution *bool             `json:"isOutOfDistribution"`
	OODScore            *float64          `json:"oodScore"`
	Predictions         *[]predictionJSON `json:"predictions"`
}

type predictionJSON struct {
	Slug       *string  `json:"slug"`
	Name       *string  `json:"name"`
	SteamAppID *int64   `json:"steamAppId"`
	Score      *float64 `json:"score"`
	Aliases    []string `json:"aliases"`
}

// classification checks that the response has the contract's shape and
// converts it.
func (r predictResponse) classification() (*Classification, error) {
	c := r.GameClassification
	switch {
	case c == nil:
		return nil, errors.New("game-classification is missing")
	case c.ModelName == nil:
		return nil, errors.New("modelName is missing")
	case c.FramesProcessed == nil || *c.FramesProcessed < 0:
		return nil, errors.New("framesProcessed is missing or negative")
	case c.IsOutOfDistribution == nil:
		return nil, errors.New("isOutOfDistribution is missing")
	case c.OODScore == nil:
		return nil, errors.New("oodScore is missing")
	case c.Predictions == nil:
		return nil, errors.New("predictions is missing")
	}
	out := &Classification{
		ModelName:           *c.ModelName,
		IsOutOfDistribution: *c.IsOutOfDistribution,
		Predictions:         make([]Prediction, len(*c.Predictions)),
	}
	for i, p := range *c.Predictions {
		switch {
		case p.Slug == nil:
			return nil, fmt.Errorf("predictions.%d.slug is missing", i)
		case p.Name == nil:
			return nil, fmt.Errorf("predictions.%d.name is missing", i)
		case p.Score == nil || *p.Score < 0 || *p.Score > 1:
			return nil, fmt.Errorf("predictions.%d.score is missing or not between 0 and 1", i)
		}
		out.Predictions[i] = Prediction{
			Slug: *p.Slug, Name: *p.Name, SteamAppID: p.SteamAppID, Score: *p.Score, Aliases: p.Aliases,
		}
	}
	return out, nil
}

func isTimeout(err error) bool {
	if errors.Is(err, context.DeadlineExceeded) {
		return true
	}
	var netErr net.Error
	return errors.As(err, &netErr) && netErr.Timeout()
}
