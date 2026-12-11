package spectest

import (
	"bytes"
	"encoding/json"
	"fmt"
	"strings"

	"github.com/santhosh-tekuri/jsonschema/v6"
)

// assertedFormats are the formats whose values are checked. Everything else
// the spec uses (uri, binary, ...) is annotation only: `uri` fields carry
// relative URLs such as /api/v1/assets/..., which a strict RFC 3986 check
// would reject although the spec means them.
var assertedFormats = map[string]bool{"date-time": true, "uuid": true}

// schemaAt compiles (once) the schema at JSON pointer ptr of the document.
func (s *Spec) schemaAt(ptr string) (*jsonschema.Schema, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if sch, ok := s.compiled[ptr]; ok {
		return sch, nil
	}
	if s.compiler == nil {
		c := jsonschema.NewCompiler()
		c.DefaultDraft(jsonschema.Draft2020)
		c.AssertFormat()
		for _, name := range s.formats {
			if !assertedFormats[name] {
				c.RegisterFormat(&jsonschema.Format{Name: name, Validate: func(any) error { return nil }})
			}
		}
		if err := c.AddResource(docURL, any(s.doc)); err != nil {
			return nil, fmt.Errorf("register document: %w", err)
		}
		s.compiler = c
	}
	sch, err := s.compiler.Compile(docURL + "#" + ptr)
	if err != nil {
		return nil, fmt.Errorf("compile schema %s: %w", ptr, err)
	}
	s.compiled[ptr] = sch
	return sch, nil
}

// decodeJSON parses JSON into the value shapes the validator expects
// (numbers as json.Number).
func decodeJSON(data []byte) (any, error) {
	return jsonschema.UnmarshalJSON(bytes.NewReader(data))
}

// validate runs sch against v and flattens the validator's output to one
// line per failing leaf, which reads better in a test log than its tree.
func validate(sch *jsonschema.Schema, v any) []string {
	err := sch.Validate(v)
	if err == nil {
		return nil
	}
	verr, ok := err.(*jsonschema.ValidationError)
	if !ok {
		return []string{err.Error()}
	}
	var out []string
	var walk func(unit *jsonschema.OutputUnit)
	walk = func(unit *jsonschema.OutputUnit) {
		if unit.Error != nil && len(unit.Errors) == 0 {
			loc := unit.InstanceLocation
			if loc == "" {
				loc = "/"
			}
			out = append(out, fmt.Sprintf("at %s: %s", loc, unit.Error))
		}
		for i := range unit.Errors {
			walk(&unit.Errors[i])
		}
	}
	walk(verr.DetailedOutput())
	if len(out) == 0 {
		out = append(out, strings.ReplaceAll(verr.Error(), "\n", "; "))
	}
	return out
}

// schemaPointers lists the JSON pointer of every schema in the document
// that the server's traffic can be checked against: named component
// schemas, media type, parameter and header schemas, and the per-event
// schemas of `x-sse-events`. It does not descend into schemas or examples.
func (s *Spec) schemaPointers() []string {
	var out []string
	var walk func(ptr string, v any, parentKey string)
	walk = func(ptr string, v any, parentKey string) {
		switch node := v.(type) {
		case map[string]any:
			for _, key := range sortedKeys(node) {
				child := node[key]
				childPtr := ptr + "/" + escape(key)
				switch {
				case key == "example" || key == "examples":
					continue
				case parentKey == "x-sse-events":
					out = append(out, childPtr)
				case key == "schema" || (ptr == "/components/schemas"):
					if _, ok := child.(map[string]any); ok {
						out = append(out, childPtr)
					}
				default:
					walk(childPtr, child, key)
				}
			}
		case []any:
			for i, child := range node {
				walk(fmt.Sprintf("%s/%d", ptr, i), child, "")
			}
		}
	}
	for _, top := range []string{"paths", "webhooks", "components"} {
		walk("/"+top, s.doc[top], top)
	}
	return out
}

// toValue converts a Go value (struct, map, raw JSON) to the validator's
// value shapes by a JSON round trip.
func toValue(body any) (any, error) {
	var data []byte
	switch b := body.(type) {
	case []byte:
		data = b
	case json.RawMessage:
		data = b
	case string:
		data = []byte(b)
	default:
		encoded, err := json.Marshal(body)
		if err != nil {
			return nil, fmt.Errorf("encode body: %w", err)
		}
		data = encoded
	}
	return decodeJSON(data)
}
