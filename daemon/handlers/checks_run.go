package handlers

import (
	"context"
	"errors"
	"fmt"
	"net"
	"net/http"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"time"

	"factory/internal/git"
)

func sub(v object, key string) map[string]any {
	m, _ := v[key].(map[string]any)
	return m
}

func num(v any) int {
	f, _ := v.(float64)
	return int(f)
}

func tail(b []byte, n int) string {
	if len(b) > n {
		b = b[len(b)-n:]
	}
	return string(b)
}

func (d *Server) runCommand(ctx context.Context, repo, sha string, spec map[string]any) (bool, string) {
	if strings.TrimSpace(stringValue(spec["run"])) == "" {
		return false, "no command: spec.run is empty"
	}
	dir := filepath.Join(d.root, "worktrees", newID("chk"))
	if _, err := git.Run(ctx, repo, "worktree", "add", "--detach", dir, sha); err != nil {
		return false, err.Error()
	}
	defer func() {
		clean, cancel := context.WithTimeout(context.Background(), 10*time.Second)
		defer cancel()
		if _, err := git.Run(clean, repo, "worktree", "remove", "--force", dir); err != nil {
			os.RemoveAll(dir)
		}
	}()
	timeout := 5 * time.Minute
	if s := num(spec["timeout_s"]); s > 0 {
		timeout = time.Duration(s) * time.Second
	}
	run, cancel := context.WithTimeout(ctx, timeout)
	defer cancel()
	cmd := exec.CommandContext(run, "sh", "-c", stringValue(spec["run"]))
	cmd.Dir, cmd.WaitDelay = dir, time.Second
	cmd.Env = []string{"PATH=" + os.Getenv("PATH"), "HOME=" + os.Getenv("HOME"), "LANG=" + os.Getenv("LANG")}
	out, err := cmd.CombinedOutput()
	evidence := tail(out, 4096)
	if errors.Is(run.Err(), context.DeadlineExceeded) {
		return false, evidence + fmt.Sprintf("\ntimed out after %s", timeout)
	}
	return err == nil, evidence
}

func runHTTP(ctx context.Context, spec map[string]any) (bool, string) {
	target, err := url.Parse(stringValue(spec["url"]))
	if err != nil {
		return false, "invalid url"
	}
	if ip := net.ParseIP(target.Hostname()); target.Hostname() != "localhost" && (ip == nil || !ip.IsLoopback()) {
		return false, "url host must be loopback, got " + target.Hostname()
	}
	method, want := stringValue(spec["method"]), num(spec["expect_status"])
	if method == "" {
		method = "GET"
	}
	if want == 0 {
		want = 200
	}
	req, err := http.NewRequestWithContext(ctx, method, target.String(), nil)
	if err != nil {
		return false, err.Error()
	}
	client := &http.Client{Timeout: 10 * time.Second, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
	resp, err := client.Do(req)
	if err != nil {
		return false, err.Error()
	}
	resp.Body.Close()
	return resp.StatusCode == want, fmt.Sprintf("%s %s: got %d, want %d", method, target, resp.StatusCode, want)
}
