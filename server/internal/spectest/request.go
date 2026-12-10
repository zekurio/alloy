package spectest

import (
	"fmt"
	"strings"
	"testing"

	"github.com/santhosh-tekuri/jsonschema/v6"
)

// RequestBodySchema returns the compiled schema of operationID's
// `application/json` request body.
func (s *Spec) RequestBodySchema(operationID string) (*jsonschema.Schema, error) {
	op, ok := s.byID[operationID]
	if !ok {
		return nil, fmt.Errorf("operation %q is not in the spec", operationID)
	}
	raw, ok := s.rawOperation(op)["requestBody"]
	if !ok {
		return nil, fmt.Errorf("%s declares no request body", operationID)
	}
	ptr, resolved, err := s.deref(op.ptr+"/requestBody", raw)
	if err != nil {
		return nil, err
	}
	body, _ := resolved.(map[string]any)
	content, _ := body["content"].(map[string]any)
	var types []string
	for mediaType, entry := range content {
		base := strings.ToLower(strings.TrimSpace(strings.Split(mediaType, ";")[0]))
		if !isJSON(base) {
			types = append(types, mediaType)
			continue
		}
		if m, _ := entry.(map[string]any); m != nil {
			if _, ok := m["schema"]; ok {
				return s.schemaAt(ptr + "/content/" + escape(mediaType) + "/schema")
			}
		}
		return nil, fmt.Errorf("%s: %s request body has no schema", operationID, mediaType)
	}
	return nil, fmt.Errorf("%s has no JSON request body (declared: %s)", operationID, strings.Join(types, ", "))
}

// RequestProblems validates a JSON request body against operationID's
// request schema. body is raw JSON ([]byte, string, json.RawMessage) or any
// value encoding/json can marshal, as testutil.Client.Do would send it.
func (s *Spec) RequestProblems(operationID string, body any) []string {
	sch, err := s.RequestBodySchema(operationID)
	if err != nil {
		return []string{err.Error()}
	}
	value, err := toValue(body)
	if err != nil {
		return []string{fmt.Sprintf("%s request: %v", operationID, err)}
	}
	var problems []string
	for _, issue := range validate(sch, value) {
		problems = append(problems, fmt.Sprintf("%s request body %s", operationID, issue))
	}
	return problems
}

// CheckRequest fails the test unless body is a legal JSON request body for
// operationID.
func (s *Spec) CheckRequest(t testing.TB, operationID string, body any) {
	t.Helper()
	if problems := s.RequestProblems(operationID, body); len(problems) > 0 {
		t.Fatalf("request fixture does not match api/openapi.yaml:\n  %s", strings.Join(problems, "\n  "))
	}
}

func (s *Spec) rawOperation(op *Operation) map[string]any {
	v, _ := s.lookup("#" + op.ptr)
	m, _ := v.(map[string]any)
	return m
}
