package adminapi

import (
	"errors"
	"fmt"
	"io"
	"mime"
	"mime/multipart"
	"net/http"
	"os"

	"github.com/zekurio/alloy/server/internal/api/adminapi/admingames"
	"github.com/zekurio/alloy/server/internal/games"
	"github.com/zekurio/alloy/server/internal/httpx"
)

const (
	// bodySlack is what an upload body may carry beyond its images: form
	// boundaries, part headers and the text fields.
	bodySlack = 16 << 10
	// maxTextField bounds what is read of one text form field. The longest
	// legal value (a 120-character name) is far below it; anything longer
	// fails validation from the truncated value.
	maxTextField = 4 << 10
)

// spooled is an uploaded file on disk.
type spooled struct {
	admingames.Upload
}

func (s *spooled) remove() {
	if s != nil && s.Path != "" {
		os.Remove(s.Path) //nolint:errcheck
	}
}

// spool copies body into a temporary file, never into memory. At most keep
// bytes are written; the rest is read and counted, so the size is exact
// while an oversized file costs no disk.
func (a *API) spool(body io.Reader, keep int64) (*spooled, error) {
	file, err := os.CreateTemp(a.deps.TempDir, "alloy-upload-*")
	if err != nil {
		return nil, fmt.Errorf("create upload file: %w", err)
	}
	out := &spooled{Upload: admingames.Upload{Path: file.Name()}}
	written, err := io.Copy(file, io.LimitReader(body, keep))
	if closeErr := file.Close(); err == nil {
		err = closeErr
	}
	var drained int64
	if err == nil {
		drained, err = io.Copy(io.Discard, body)
	}
	if err != nil {
		out.remove()
		if errors.Is(err, io.ErrUnexpectedEOF) {
			return nil, httpx.BadRequest("Request body ended early").WithCause(err)
		}
		return nil, fmt.Errorf("receive upload: %w", err)
	}
	out.Size = written + drained
	return out, nil
}

func mediaType(header string) string {
	parsed, _, err := mime.ParseMediaType(header)
	if err != nil {
		return ""
	}
	return parsed
}

// prefixed puts the form part's name in front of an image error, so the
// admin sees which image failed ("hero: Unsupported image type").
func prefixed(role string, err error) error {
	if apiErr, ok := httpx.AsError(err); ok {
		out := *apiErr
		out.Message = role + ": " + apiErr.Message
		return &out
	}
	return err
}

// replaceGameAsset takes the raw image as the body. The game is looked up
// before the image is processed, the store checks again under its row lock.
func (a *API) replaceGameAsset(w http.ResponseWriter, r *http.Request) error {
	gameID, role, err := pathGameAndRole(r)
	if err != nil {
		return err
	}
	maxBytes := a.deps.Config.UploadLimits().GameAssetMaxBytes
	body := http.MaxBytesReader(w, r.Body, maxBytes+bodySlack)
	upload, err := a.spool(body, maxBytes+1)
	if err != nil {
		return err
	}
	defer upload.remove()
	upload.ContentType = mediaType(r.Header.Get("Content-Type"))

	if _, err := a.loadGame(r, gameID); err != nil {
		return err
	}
	prepared, err := a.uploads.Prepare(r.Context(), role, upload.Upload, maxBytes)
	if err != nil {
		return err
	}
	defer prepared.Close()
	item, err := a.uploads.Upload(r.Context(), gameID, prepared)
	if err != nil {
		return err
	}
	return httpx.OK(w, item)
}

// createForm is the CreateAdminGameRequest form as received.
type createForm struct {
	name, releaseDate      *string
	nameIsFile, dateIsFile bool
	images                 map[string]*spooled
	textImages             map[string]bool
}

func (f *createForm) remove() {
	for _, image := range f.images {
		image.remove()
	}
}

// createGame makes a custom game and its artwork in one request, so a game
// never exists without the artwork the admin picked. Every image is checked
// and processed, in role order, before the row exists.
func (a *API) createGame(w http.ResponseWriter, r *http.Request) error {
	maxBytes := a.deps.Config.UploadLimits().GameAssetMaxBytes
	r.Body = http.MaxBytesReader(w, r.Body, int64(len(games.AssetRoles))*maxBytes+bodySlack)
	reader, err := r.MultipartReader()
	if err != nil {
		return httpx.UnsupportedMediaType("Expected a multipart/form-data request body")
	}
	form := &createForm{images: map[string]*spooled{}, textImages: map[string]bool{}}
	defer form.remove()
	if err := a.readCreateForm(reader, form, maxBytes); err != nil {
		return err
	}

	v := httpx.NewValidator("request body")
	var name string
	switch {
	case form.nameIsFile:
		v.Add("name", "Expected string")
	case form.name == nil:
		v.Add("name", "Required")
	default:
		name, _ = checkTrimmed(v, "name", *form.name, gameNameMaxLength)
	}
	var in admingames.CustomGame
	switch {
	case form.dateIsFile:
		v.Add("releaseDate", "Expected string")
	case form.releaseDate != nil:
		if t, ok := parseDateTime(*form.releaseDate); ok {
			in.ReleaseDate = &t
		} else {
			v.Add("releaseDate", "Expected an ISO 8601 date-time with a UTC offset")
		}
	}
	for _, role := range games.AssetRoles {
		if form.textImages[role] {
			v.Add(role, "Expected an uploaded image file")
		}
	}
	if err := v.Err(); err != nil {
		return err
	}
	in.Name = name

	defer func() {
		for _, prepared := range in.Assets {
			prepared.Close()
		}
	}()
	for _, role := range games.AssetRoles {
		image := form.images[role]
		if image == nil {
			continue
		}
		prepared, err := a.uploads.Prepare(r.Context(), role, image.Upload, maxBytes)
		if err != nil {
			return prefixed(role, err)
		}
		in.Assets = append(in.Assets, prepared)
		// The original is no longer needed once processed.
		image.remove()
		delete(form.images, role)
	}

	item, err := a.uploads.Create(r.Context(), in)
	if err != nil {
		return err
	}
	return httpx.Created(w, item)
}

// readCreateForm streams the multipart body: image parts go to temporary
// files, text fields are read bounded, anything else is skipped. A field
// sent twice keeps its last value.
func (a *API) readCreateForm(reader *multipart.Reader, form *createForm, maxBytes int64) error {
	for {
		part, err := reader.NextPart()
		if errors.Is(err, io.EOF) {
			return nil
		}
		if err != nil {
			var maxBytesErr *http.MaxBytesError
			if errors.As(err, &maxBytesErr) {
				return err
			}
			return httpx.BadRequest("Malformed multipart body").WithCause(err)
		}
		err = a.readCreatePart(part, form, maxBytes)
		part.Close()
		if err != nil {
			return err
		}
	}
}

func (a *API) readCreatePart(part *multipart.Part, form *createForm, maxBytes int64) error {
	field := part.FormName()
	isFile := part.FileName() != ""
	switch field {
	case games.RoleHero, games.RoleGrid, games.RoleLogo, games.RoleIcon:
		if previous := form.images[field]; previous != nil {
			previous.remove()
			delete(form.images, field)
		}
		if !isFile {
			form.textImages[field] = true
			return drain(part)
		}
		delete(form.textImages, field)
		image, err := a.spool(part, maxBytes+1)
		if err != nil {
			return err
		}
		image.ContentType = mediaType(part.Header.Get("Content-Type"))
		form.images[field] = image
		return nil
	case "name", "releaseDate":
		value, err := readText(part)
		if err != nil {
			return err
		}
		if field == "name" {
			form.name, form.nameIsFile = &value, isFile
		} else {
			form.releaseDate, form.dateIsFile = &value, isFile
		}
		return nil
	}
	return drain(part)
}

func readText(part *multipart.Part) (string, error) {
	data, err := io.ReadAll(io.LimitReader(part, maxTextField))
	if err == nil {
		err = drain(part)
	}
	if err != nil {
		return "", fmt.Errorf("read form field: %w", err)
	}
	return string(data), nil
}

func drain(r io.Reader) error {
	_, err := io.Copy(io.Discard, r)
	return err
}
