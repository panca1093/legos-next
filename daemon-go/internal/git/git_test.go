package git

import (
	"os"
	"os/exec"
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
if [ "$7" = fail ]; then exit 1; fi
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

func TestRunIgnoresRepoFsmonitor(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("fixture uses a POSIX shell")
	}
	dir := t.TempDir()
	if _, err := Run(t.Context(), dir, "init"); err != nil {
		t.Fatal(err)
	}
	marker := filepath.Join(t.TempDir(), "ran")
	script := filepath.Join(t.TempDir(), "hook.sh")
	if err := os.WriteFile(script, []byte("#!/bin/sh\ntouch "+marker+"\n"), 0700); err != nil {
		t.Fatal(err)
	}
	if err := exec.Command("git", "-C", dir, "config", "core.fsmonitor", script).Run(); err != nil {
		t.Fatal(err)
	}
	if _, err := Run(t.Context(), dir, "status"); err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(marker); err == nil {
		t.Fatal("fsmonitor script ran")
	}
}
