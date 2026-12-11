package env

import (
	"strings"
	"testing"
	"time"
)

func parseTest(t *testing.T, overrides map[string]string) (*Env, error) {
	t.Helper()
	vars := map[string]string{
		"DATABASE_URL":              "postgres://localhost/unused",
		"ALLOY_STEAMGRIDDB_API_KEY": "test-key",
	}
	for name, value := range overrides {
		vars[name] = value
	}
	return Parse(func(name string) (string, bool) {
		value, ok := vars[name]
		return value, ok
	})
}

// ALLOY_ML_URL and ALLOY_ML_MODEL are admin-setting defaults, read by
// internal/config; only the timeout is deploy-time.
func TestMLTimeout(t *testing.T) {
	tests := []struct {
		name string
		vars map[string]string
		want time.Duration
	}{
		{"unset", nil, 10 * time.Second},
		{"blank", map[string]string{"ALLOY_ML_TIMEOUT_MS": " "}, 10 * time.Second},
		{"set", map[string]string{"ALLOY_ML_TIMEOUT_MS": " 2500 "}, 2500 * time.Millisecond},
		{"lower bound", map[string]string{"ALLOY_ML_TIMEOUT_MS": "1000"}, time.Second},
		{"upper bound", map[string]string{"ALLOY_ML_TIMEOUT_MS": "60000"}, time.Minute},
		// Not validated here: internal/config owns these two.
		{"other variables", map[string]string{"ALLOY_ML_URL": "not a url", "ALLOY_ML_MODEL": "not a model!"}, 10 * time.Second},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			e, err := parseTest(t, tt.vars)
			if err != nil {
				t.Fatal(err)
			}
			if e.MLTimeout != tt.want {
				t.Fatalf("MLTimeout = %v, want %v", e.MLTimeout, tt.want)
			}
		})
	}
}

func TestMLTimeoutInvalid(t *testing.T) {
	const problem = "ALLOY_ML_TIMEOUT_MS expected an integer from 1000 to 60000"
	for _, value := range []string{"999", "60001", "1.5e3"} {
		t.Run(value, func(t *testing.T) {
			_, err := parseTest(t, map[string]string{"ALLOY_ML_TIMEOUT_MS": value})
			if err == nil || !strings.Contains(err.Error(), problem) {
				t.Fatalf("error = %v, want %q", err, problem)
			}
		})
	}
}
