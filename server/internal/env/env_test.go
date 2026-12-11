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

func TestMLSettings(t *testing.T) {
	tests := []struct {
		name string
		vars map[string]string
		want ML
	}{
		{"unset", nil, ML{Timeout: 10 * time.Second, Model: "alloy-game-v1"}},
		{"blank", map[string]string{"ALLOY_ML_URL": "  ", "ALLOY_ML_TIMEOUT_MS": "", "ALLOY_ML_MODEL": " "},
			ML{Timeout: 10 * time.Second, Model: "alloy-game-v1"}},
		{"set", map[string]string{"ALLOY_ML_URL": " http://127.0.0.1:3104/ ", "ALLOY_ML_TIMEOUT_MS": "2500", "ALLOY_ML_MODEL": " other-model "},
			ML{URL: "http://127.0.0.1:3104", Timeout: 2500 * time.Millisecond, Model: "other-model"}},
		{"path prefix", map[string]string{"ALLOY_ML_URL": "HTTPS://ML.example.com/classifier/?x=1#y"},
			ML{URL: "https://ml.example.com/classifier", Timeout: 10 * time.Second, Model: "alloy-game-v1"}},
		{"timeout bounds", map[string]string{"ALLOY_ML_TIMEOUT_MS": "60000"},
			ML{Timeout: time.Minute, Model: "alloy-game-v1"}},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			e, err := parseTest(t, tt.vars)
			if err != nil {
				t.Fatal(err)
			}
			if e.ML != tt.want {
				t.Fatalf("ML = %+v, want %+v", e.ML, tt.want)
			}
		})
	}
}

func TestMLSettingsInvalid(t *testing.T) {
	tests := []struct{ name, value, problem string }{
		{"ALLOY_ML_URL", "127.0.0.1:3104", "ALLOY_ML_URL expected an absolute http(s) URL"},
		{"ALLOY_ML_URL", "ftp://ml.example.com", "ALLOY_ML_URL expected an absolute http(s) URL"},
		{"ALLOY_ML_URL", "http://", "ALLOY_ML_URL expected an absolute http(s) URL"},
		{"ALLOY_ML_TIMEOUT_MS", "999", "ALLOY_ML_TIMEOUT_MS expected an integer from 1000 to 60000"},
		{"ALLOY_ML_TIMEOUT_MS", "60001", "ALLOY_ML_TIMEOUT_MS expected an integer from 1000 to 60000"},
		{"ALLOY_ML_TIMEOUT_MS", "1.5e3", "ALLOY_ML_TIMEOUT_MS expected an integer from 1000 to 60000"},
	}
	for _, tt := range tests {
		t.Run(tt.name+"="+tt.value, func(t *testing.T) {
			_, err := parseTest(t, map[string]string{tt.name: tt.value})
			if err == nil || !strings.Contains(err.Error(), tt.problem) {
				t.Fatalf("error = %v, want %q", err, tt.problem)
			}
		})
	}
}
