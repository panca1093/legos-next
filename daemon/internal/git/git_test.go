package git

import (
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

func TestRunRawKeepsStderrOutOfStdout(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("fixture uses a POSIX shell")
	}
	dir := t.TempDir()
	t.Setenv("PATH", dir)
	program := `#!/bin/sh
printf 'filename\000'
printf 'git diagnostic\n' >&2
if [ "$5" = fail ]; then exit 1; fi
`
	if err := os.WriteFile(filepath.Join(dir, "git"), []byte(program), 0700); err != nil {
		t.Fatal(err)
	}
	out, err := RunRaw(t.Context(), dir, "list")
	if err != nil || out != "filename\x00" {
		t.Fatalf("stdout: got %q, error %v", out, err)
	}
	if _, err := RunRaw(t.Context(), dir, "fail"); err == nil || !strings.Contains(err.Error(), "git diagnostic") {
		t.Fatalf("error missing stderr: %v", err)
	}
}
