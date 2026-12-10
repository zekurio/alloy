package env

import (
	"bufio"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
)

// loadDotenv fills unset variables from the nearest .env file, walking up
// from the working directory and stopping at the repository root so a stray
// ~/.env cannot leak in. Variables already set always win.
func loadDotenv() error {
	dir, err := os.Getwd()
	if err != nil {
		return nil
	}
	for {
		candidate := filepath.Join(dir, ".env")
		if file, err := os.Open(candidate); err == nil {
			defer file.Close()
			return applyDotenv(file)
		} else if !errors.Is(err, fs.ErrNotExist) {
			return err
		}
		if exists(filepath.Join(dir, ".git")) || exists(filepath.Join(dir, "pnpm-workspace.yaml")) {
			return nil
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			return nil
		}
		dir = parent
	}
}

func exists(path string) bool {
	_, err := os.Stat(path)
	return err == nil
}

func applyDotenv(file *os.File) error {
	scanner := bufio.NewScanner(file)
	scanner.Buffer(make([]byte, 0, 64*1024), 1024*1024)
	for scanner.Scan() {
		name, value, ok := parseDotenvLine(scanner.Text())
		if !ok {
			continue
		}
		if _, set := os.LookupEnv(name); !set {
			if err := os.Setenv(name, value); err != nil {
				return err
			}
		}
	}
	return scanner.Err()
}

func parseDotenvLine(line string) (name, value string, ok bool) {
	line = strings.TrimSpace(line)
	if line == "" || strings.HasPrefix(line, "#") {
		return "", "", false
	}
	line = strings.TrimPrefix(line, "export ")
	name, value, found := strings.Cut(line, "=")
	name = strings.TrimSpace(name)
	if !found || name == "" {
		return "", "", false
	}
	value = strings.TrimSpace(value)
	if len(value) >= 2 {
		quote := value[0]
		if (quote == '"' || quote == '\'' || quote == '`') && value[len(value)-1] == quote {
			value = value[1 : len(value)-1]
			if quote == '"' {
				value = strings.ReplaceAll(value, `\n`, "\n")
			}
			return name, value, true
		}
	}
	// An unquoted value ends at an inline comment.
	if index := strings.Index(value, " #"); index >= 0 {
		value = strings.TrimSpace(value[:index])
	}
	return name, value, true
}
