package commands

import (
	"context"
	"crypto/sha256"
	"io"
	"net"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"

	"factory/internal/store"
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

func TestInitThenServeResolveSameDataDir(t *testing.T) {
	fakePath(t, map[string]string{"claude-agent-acp": ""})
	home := t.TempDir()
	t.Setenv("HOME", home)
	t.Chdir(t.TempDir())
	port := freePort(t)

	out := captureStdout(t, func() {
		if err := runInit(context.Background(), []string{"-port", strconv.Itoa(port)}); err != nil {
			t.Fatal(err)
		}
	})
	code := strings.TrimSpace(out[strings.LastIndex(out, ": ")+2:])

	data, err := resolveDataDir("", ".factory")
	if err != nil {
		t.Fatal(err)
	}
	if mustEval(t, data) != mustEval(t, filepath.Join(home, ".legos")) {
		t.Fatalf("resolved %s, want ~/.legos", data)
	}
	if got, err := configPort(data, 7420, false); err != nil || got != port {
		t.Fatalf("port from config: %d %v", got, err)
	}
	if got, _ := configPort(data, 9999, true); got != 9999 {
		t.Fatalf("explicit -port must win, got %d", got)
	}
	db, err := store.Open(filepath.Join(data, "legos.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	digest := sha256.Sum256([]byte(code))
	var n int
	if err := db.QueryRow("SELECT count(*) FROM pairing_codes WHERE digest=?", digest[:]).Scan(&n); err != nil || n != 1 {
		t.Fatalf("pairing code from init not in resolved db: %d %v", n, err)
	}
}

func TestExplicitDataWinsAndLocalFactoryBeatsHome(t *testing.T) {
	home := t.TempDir()
	t.Setenv("HOME", home)
	if err := os.MkdirAll(filepath.Join(home, ".legos"), 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(home, ".legos", "config.toml"), []byte("port = 1\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	cwd := t.TempDir()
	t.Chdir(cwd)
	if err := os.Mkdir(".factory", 0o700); err != nil {
		t.Fatal(err)
	}
	explicit := t.TempDir()
	if got, _ := resolveDataDir(explicit, ".factory"); got != explicit {
		t.Fatalf("explicit -data lost: %s", got)
	}
	if got, _ := resolveDataDir("", ".factory"); mustEval(t, got) != mustEval(t, filepath.Join(cwd, ".factory")) {
		t.Fatalf("./.factory should win over ~/.legos: %s", got)
	}
}

func TestConfigRefusesNonLoopbackBind(t *testing.T) {
	data := t.TempDir()
	if err := os.WriteFile(filepath.Join(data, "config.toml"), []byte("port = 7420\nbind = \"lan\"\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := configPort(data, 7420, false); err == nil {
		t.Fatal("non-loopback bind accepted")
	}
}

func mustEval(t *testing.T, p string) string {
	t.Helper()
	r, err := filepath.EvalSymlinks(p)
	if err != nil {
		t.Fatal(err)
	}
	return r
}

func captureStdout(t *testing.T, fn func()) string {
	t.Helper()
	r, w, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	old := os.Stdout
	os.Stdout = w
	fn()
	os.Stdout = old
	w.Close()
	b, _ := io.ReadAll(r)
	return string(b)
}
