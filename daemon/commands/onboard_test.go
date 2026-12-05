package commands

import (
	"context"
	"net"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"

	"factory/testdata/fakeengine"
)

func TestMain(m *testing.M) {
	if os.Getenv("LEGOS_TEST_ENGINE") == "1" {
		fakeengine.Run()
		return
	}
	os.Exit(m.Run())
}

func fakePath(t *testing.T, names map[string]string) {
	t.Helper()
	dir := t.TempDir()
	self, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	for name, body := range names {
		if body == "" {
			body = `LEGOS_TEST_ENGINE=1 exec ` + self + ` -test.run=NONE`
		}
		script := "#!/bin/sh\n[ \"$1\" = --version ] && { echo '" + name + " 1.2.3'; exit 0; }\n" + body + "\n"
		if err := os.WriteFile(filepath.Join(dir, name), []byte(script), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	t.Setenv("PATH", dir+":/usr/bin:/bin")
}

func freePort(t *testing.T) int {
	t.Helper()
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer ln.Close()
	return ln.Addr().(*net.TCPAddr).Port
}

func TestInitAndDoctor(t *testing.T) {
	fakePath(t, map[string]string{"claude-agent-acp": "", "codex-acp": ""})
	ctx := context.Background()
	data := filepath.Join(t.TempDir(), "legos")
	port := strconv.Itoa(freePort(t))

	if err := runInit(ctx, []string{"-data", data, "-port", port}); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"config.toml", "legos.db"} {
		if _, err := os.Stat(filepath.Join(data, name)); err != nil {
			t.Fatal(err)
		}
	}
	info, err := os.Stat(filepath.Join(data, "secret.key"))
	if err != nil || info.Mode().Perm() != 0o600 || info.Size() != 32 {
		t.Fatalf("secret.key: %v %v", info, err)
	}
	cfg, _ := os.ReadFile(filepath.Join(data, "config.toml"))
	if !strings.Contains(string(cfg), `bind = "loopback"`) || !strings.Contains(string(cfg), "claude-agent-acp") || !strings.Contains(string(cfg), "1.2.3") {
		t.Fatalf("config: %s", cfg)
	}
	key1, _ := os.ReadFile(filepath.Join(data, "secret.key"))
	if err := runInit(ctx, []string{"-data", data, "-port", port}); err != nil {
		t.Fatal(err)
	}
	if key2, _ := os.ReadFile(filepath.Join(data, "secret.key")); string(key1) != string(key2) {
		t.Fatal("secret.key changed on re-init")
	}

	if err := runDoctor(ctx, []string{"-data", data, "-port", port}); err != nil {
		t.Fatalf("doctor on fresh init: %v", err)
	}

	t.Run("broken mode", func(t *testing.T) {
		if err := os.Chmod(data, 0o755); err != nil {
			t.Fatal(err)
		}
		defer os.Chmod(data, 0o700)
		err := runDoctor(ctx, []string{"-data", data, "-port", port})
		if err == nil || !strings.Contains(err.Error(), "mode 755") || strings.Count(err.Error(), "\n") != 0 {
			t.Fatalf("got %v", err)
		}
	})
	t.Run("occupied port", func(t *testing.T) {
		ln, err := net.Listen("tcp", "127.0.0.1:0")
		if err != nil {
			t.Fatal(err)
		}
		defer ln.Close()
		err = runDoctor(ctx, []string{"-data", data, "-port", strconv.Itoa(ln.Addr().(*net.TCPAddr).Port)})
		if err == nil || !strings.HasPrefix(err.Error(), "port ") || strings.Count(err.Error(), "\n") != 0 {
			t.Fatalf("got %v", err)
		}
	})
	t.Run("failing engine", func(t *testing.T) {
		fakePath(t, map[string]string{"claude-agent-acp": "exit 1", "codex-acp": "exit 1"})
		err := runDoctor(ctx, []string{"-data", data, "-port", port})
		if err == nil || len(strings.Split(err.Error(), "\n")) != 2 {
			t.Fatalf("want 2 failure lines, got %v", err)
		}
	})
	t.Run("no engine", func(t *testing.T) {
		fakePath(t, nil)
		if err := runDoctor(ctx, []string{"-data", data, "-port", port}); err == nil || !strings.Contains(err.Error(), "no engine installed") {
			t.Fatalf("got %v", err)
		}
	})
}

func TestInitRefusesNonLoopbackBind(t *testing.T) {
	for _, bind := range []string{"lan", "tailnet", "bogus"} {
		data := t.TempDir()
		if err := runInit(context.Background(), []string{"-data", data, "-bind", bind}); err == nil {
			t.Fatalf("bind %s accepted", bind)
		}
		if _, err := os.Stat(filepath.Join(data, "config.toml")); err == nil {
			t.Fatalf("bind %s wrote config", bind)
		}
	}
}
