package worktree

import (
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func TestWorktreeLifecycle(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
	defer cancel()

	repo := t.TempDir()
	worktree := filepath.Join(repo, ".factory", "wt", "job-healthz")
	branch := "job/healthz"

	git := func(dir string, args ...string) string {
		t.Helper()
		config := []string{
			"-c", "core.hooksPath=" + filepath.Join(repo, ".git", "disabled-hooks"),
			"-c", "user.name=Worktree Spike",
			"-c", "user.email=worktree-spike@example.invalid",
			"-c", "commit.gpgSign=false",
		}
		cmd := exec.CommandContext(ctx, "git", append(config, args...)...)
		cmd.Dir = dir
		output, err := cmd.CombinedOutput()
		if err != nil {
			t.Fatalf("git %v: %v\n%s", args, err, output)
		}
		return strings.TrimSpace(string(output))
	}

	write := func(path, content string) {
		t.Helper()
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}

	git(repo, "init", "-b", "main")
	write(filepath.Join(repo, ".git", "info", "exclude"), "/.factory/wt/\n")
	write(filepath.Join(repo, "routes.txt"), "GET /readyz\n")
	git(repo, "add", "routes.txt")
	git(repo, "commit", "-m", "Set up fixture")
	base := git(repo, "rev-parse", "HEAD")

	git(repo, "worktree", "add", "-b", branch, worktree, "main")
	write(filepath.Join(worktree, "routes.txt"), "GET /readyz\nGET /healthz\n")
	if diff := git(worktree, "diff", base, "--", "routes.txt"); !strings.Contains(diff, "+GET /healthz") {
		t.Fatalf("worktree diff is missing the route: %s", diff)
	}
	if dirty := git(repo, "status", "--porcelain"); dirty != "" {
		t.Fatalf("job edits leaked into base: %s", dirty)
	}

	git(worktree, "add", "routes.txt")
	git(worktree, "commit", "-m", "Add health route")
	candidate := git(worktree, "rev-parse", "HEAD^{tree}")

	git(repo, "merge", "--squash", branch)
	git(repo, "commit", "-m", "Add health route")
	if tree := git(repo, "rev-parse", "HEAD^{tree}"); tree != candidate {
		t.Fatalf("merged tree %s differs from candidate %s", tree, candidate)
	}
	if parents := git(repo, "show", "-s", "--format=%P", "HEAD"); parents != base {
		t.Fatalf("expected one parent %s, got %s", base, parents)
	}

	git(repo, "worktree", "remove", worktree)
	git(repo, "branch", "-D", branch)
	if entries := git(repo, "worktree", "list", "--porcelain"); strings.Count(entries, "worktree ") != 1 {
		t.Fatalf("expected only the base worktree: %s", entries)
	}
	if _, err := os.Stat(worktree); !os.IsNotExist(err) {
		t.Fatalf("expected worktree directory to be removed, stat returned %v", err)
	}
	if dirty := git(repo, "status", "--porcelain"); dirty != "" {
		t.Fatalf("base is dirty after merge: %s", dirty)
	}
}
