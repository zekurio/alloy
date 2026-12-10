package spectest

import (
	"fmt"
	"slices"
	"sort"
	"strconv"
	"strings"
)

// The checks below keep the spec itself usable by this package. They return
// problems instead of failing so the package's tests can list all of them.

// operationIDProblems reports operations without an id and duplicate ids.
func (s *Spec) operationIDProblems() []string {
	return slices.Clone(s.indexProblems)
}

// refProblems reports every `$ref` that is not local or does not resolve.
func (s *Spec) refProblems() []string {
	var out []string
	var walk func(ptr string, v any)
	walk = func(ptr string, v any) {
		switch node := v.(type) {
		case map[string]any:
			if ref, ok := node["$ref"].(string); ok {
				if _, err := s.lookup(ref); err != nil {
					out = append(out, fmt.Sprintf("%s: %v", ptr, err))
				}
			}
			for _, key := range sortedKeys(node) {
				walk(ptr+"/"+escape(key), node[key])
			}
		case []any:
			for i, child := range node {
				walk(fmt.Sprintf("%s/%d", ptr, i), child)
			}
		}
	}
	walk("", s.doc)
	return out
}

// schemaProblems compiles every schema the document declares.
func (s *Spec) schemaProblems() []string {
	var out []string
	for _, ptr := range s.schemaPointers() {
		if _, err := s.schemaAt(ptr); err != nil {
			out = append(out, strings.ReplaceAll(err.Error(), "\n", "\n    "))
		}
	}
	return out
}

// responseProblems reports operations without a 2xx/3xx response and
// x-error-codes entries that break the README's rules: every status in the
// map is a declared response, and generic codes are never listed.
func (s *Spec) responseProblems() []string {
	var out []string
	for _, op := range s.ops {
		success := false
		for _, key := range op.Statuses {
			if key != "" && (key[0] == '2' || key[0] == '3') {
				success = true
			}
		}
		if !success {
			out = append(out, fmt.Sprintf("%s: no 2xx or 3xx response", op.ID))
		}
		for status, codes := range op.ErrorCodes {
			if !slices.Contains(op.Statuses, status) {
				out = append(out, fmt.Sprintf("%s: x-error-codes lists status %s, which is not a declared response", op.ID, status))
			}
			n, err := strconv.Atoi(status)
			if err != nil {
				out = append(out, fmt.Sprintf("%s: x-error-codes key %q is not a status code", op.ID, status))
				continue
			}
			for _, code := range codes {
				if slices.Contains(GenericErrorCodes[n], code) {
					out = append(out, fmt.Sprintf("%s: x-error-codes %s lists generic code %q", op.ID, status, code))
				}
			}
		}
	}
	sort.Strings(out)
	return out
}

// securityProblems reports operations whose `security` is not one of the
// three documented forms.
func (s *Spec) securityProblems() []string {
	var out []string
	for _, op := range s.ops {
		if op.Security == SecurityUnknown {
			out = append(out, fmt.Sprintf("%s: security is missing or not one of the forms in api/README.md", op.ID))
		}
	}
	return out
}
