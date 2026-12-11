package spectest

import (
	"strings"
	"testing"
)

// These tests run against the real api/openapi.yaml.

func report(t *testing.T, what string, problems []string) {
	t.Helper()
	if len(problems) > 0 {
		t.Errorf("%s (%d):\n  %s", what, len(problems), strings.Join(problems, "\n  "))
	}
}

func TestSpecParses(t *testing.T) {
	s := Load(t)
	if s.Prefix() != "/api/v1" {
		t.Errorf("prefix = %q, want /api/v1", s.Prefix())
	}
	if len(s.Operations()) == 0 {
		t.Fatal("spec has no operations")
	}
	for _, op := range s.Operations() {
		if !strings.HasPrefix(op.FullPath, "/api/v1/") {
			t.Errorf("%s: full path %q", op.ID, op.FullPath)
		}
	}
}

func TestSpecOperationIDsUnique(t *testing.T) {
	report(t, "operation id problems", Load(t).operationIDProblems())
}

func TestSpecRefsResolve(t *testing.T) {
	report(t, "unresolved $refs", Load(t).refProblems())
}

func TestSpecSchemasCompile(t *testing.T) {
	s := Load(t)
	if len(s.schemaPointers()) == 0 {
		t.Fatal("found no schemas")
	}
	report(t, "schemas that do not compile", s.schemaProblems())
}

func TestSpecResponses(t *testing.T) {
	report(t, "response problems", Load(t).responseProblems())
}

func TestSpecSecurityForms(t *testing.T) {
	report(t, "security problems", Load(t).securityProblems())
}
