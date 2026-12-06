package handlers

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"net/http"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"unicode/utf8"

	"factory/internal/git"
)

const maxFilePreview = 1 << 20

func (d *Server) worktreeFiles(ctx context.Context, id, prefix string) (string, []string, error) {
	tree, err := d.db.Get("worktrees", id)
	if err != nil {
		return "", nil, err
	}
	if tree["state"] != "active" {
		return "", nil, conflict("The worktree is no longer available")
	}
	dir := stringValue(tree["path"])
	args := []string{"--literal-pathspecs", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--"}
	if prefix != "" {
		args = append(args, prefix)
	}
	out, err := git.RunRaw(ctx, dir, args...)
	if err != nil {
		return "", nil, err
	}
	return dir, strings.Split(out, "\x00"), nil
}

func worktreePath(r *http.Request, optional bool) (string, error) {
	name := r.URL.Query().Get("path")
	if name == "" && optional {
		return "", nil
	}
	if !fs.ValidPath(name) || name == "." || strings.ContainsAny(name, "\\\x00") {
		return "", bad("Choose a relative file path inside this worktree")
	}
	return name, nil
}

func (d *Server) listWorktreeFiles(w http.ResponseWriter, r *http.Request, _ string) error {
	name, err := worktreePath(r, true)
	if err != nil {
		return err
	}
	prefix := name
	if prefix != "" {
		prefix += "/"
	}
	_, files, err := d.worktreeFiles(r.Context(), r.PathValue("worktree_id"), prefix)
	if err != nil {
		return err
	}
	children := make(map[string]string)
	for _, file := range files {
		child, ok := strings.CutPrefix(file, prefix)
		if !ok || child == "" {
			continue
		}
		part, _, directory := strings.Cut(child, "/")
		if directory {
			children[part] = "dir"
		} else if children[part] != "dir" {
			children[part] = "file"
		}
	}
	if name != "" && len(children) == 0 {
		return sql.ErrNoRows
	}
	entries := make([]object, 0, len(children))
	for name, kind := range children {
		entries = append(entries, object{"name": name, "kind": kind})
	}
	slices.SortFunc(entries, func(a, b object) int {
		if a["kind"] != b["kind"] {
			return strings.Compare(stringValue(a["kind"]), stringValue(b["kind"]))
		}
		return strings.Compare(stringValue(a["name"]), stringValue(b["name"]))
	})
	reply(w, 200, object{"path": name, "entries": entries})
	return nil
}

func (d *Server) readWorktreeFile(w http.ResponseWriter, r *http.Request, _ string) error {
	name, err := worktreePath(r, false)
	if err != nil {
		return err
	}
	dir, files, err := d.worktreeFiles(r.Context(), r.PathValue("worktree_id"), name)
	if err != nil {
		return err
	}
	if !slices.Contains(files, name) {
		return sql.ErrNoRows
	}
	root, err := os.OpenRoot(dir)
	if err != nil {
		return err
	}
	defer root.Close()
	local := filepath.FromSlash(name)
	info, err := root.Lstat(local)
	if err != nil || !info.Mode().IsRegular() {
		return problem{422, "file_unavailable", "Only regular files inside the worktree can be previewed"}
	}
	file, err := root.Open(local)
	if err != nil {
		return problem{422, "file_unavailable", "The file is unavailable inside the worktree"}
	}
	defer file.Close()
	info, err = file.Stat()
	if err != nil || !info.Mode().IsRegular() {
		return problem{422, "file_unavailable", "Only regular files inside the worktree can be previewed"}
	}
	content, err := io.ReadAll(io.LimitReader(file, maxFilePreview+1))
	if err != nil {
		return err
	}
	if len(content) > maxFilePreview || !utf8.Valid(content) || strings.ContainsRune(string(content), 0) {
		return problem{422, "unsupported_preview", "Choose a UTF-8 text file no larger than 1 MiB"}
	}
	reply(w, 200, object{"path": name, "language": strings.TrimPrefix(path.Ext(name), "."), "content": string(content)})
	return nil
}

func (d *Server) readWorktreeDiff(w http.ResponseWriter, r *http.Request, _ string) error {
	ctx := r.Context()
	tree, err := d.db.Get("worktrees", r.PathValue("worktree_id"))
	if err != nil {
		return err
	}
	if tree["state"] != "active" {
		return conflict("The worktree is no longer available")
	}
	dir, base := stringValue(tree["path"]), stringValue(tree["base_sha"])
	prefix := []string{"--literal-pathspecs", "diff", "--no-ext-diff", "--no-textconv", "--no-renames"}
	stats, err := git.RunRaw(ctx, dir, append(slices.Clone(prefix), "--numstat", "-z", base, "--")...)
	if err != nil {
		return err
	}
	changes, err := git.RunRaw(ctx, dir, append(slices.Clone(prefix), "--name-status", "-z", base, "--")...)
	if err != nil {
		return err
	}
	statusByPath := make(map[string]string)
	fields := strings.Split(strings.TrimSuffix(changes, "\x00"), "\x00")
	for i := 0; i+1 < len(fields); i += 2 {
		statusByPath[fields[i+1]] = fields[i]
	}
	files := []object{}
	added, removed, size := 0, 0, 0
	for record := range strings.SplitSeq(stats, "\x00") {
		parts := strings.SplitN(record, "\t", 3)
		if len(parts) != 3 {
			continue
		}
		a, _ := strconv.Atoi(parts[0])
		b, _ := strconv.Atoi(parts[1])
		name := parts[2]
		patch, err := git.RunRaw(ctx, dir, append(slices.Clone(prefix), "--no-color", base, "--", name)...)
		if err != nil {
			return err
		}
		size += len(patch)
		if size > maxFilePreview {
			return diffTooLarge
		}
		added, removed = added+a, removed+b
		files = append(files, object{"path": name, "change": statusByPath[name], "added": a, "removed": b, "patch": patch})
	}
	untracked, err := git.RunRaw(ctx, dir, "ls-files", "-z", "--others", "--exclude-standard", "--")
	if err != nil {
		return err
	}
	root, err := os.OpenRoot(dir)
	if err != nil {
		return err
	}
	defer root.Close()
	for name := range strings.SplitSeq(untracked, "\x00") {
		if !fs.ValidPath(name) || name == "." {
			continue
		}
		patch, count, err := addedFilePatch(root, name)
		if errors.Is(err, fs.ErrNotExist) {
			continue
		}
		if err != nil {
			return err
		}
		size += len(patch)
		if size > maxFilePreview {
			return diffTooLarge
		}
		added += count
		files = append(files, object{"path": name, "change": "A", "added": count, "removed": 0, "patch": patch})
	}
	slices.SortFunc(files, func(a, b object) int { return strings.Compare(stringValue(a["path"]), stringValue(b["path"])) })
	reply(w, 200, object{"base": base, "added": added, "removed": removed, "files": files})
	return nil
}

var diffTooLarge = problem{422, "unsupported_preview", "This diff exceeds the 1 MiB preview limit"}

func addedFilePatch(root *os.Root, name string) (string, int, error) {
	local := filepath.FromSlash(name)
	info, err := root.Lstat(local)
	if err != nil {
		return "", 0, err
	}
	var content []byte
	mode := "100644"
	switch {
	case info.Mode()&os.ModeSymlink != 0:
		target, err := root.Readlink(local)
		if err != nil {
			return "", 0, err
		}
		content, mode = []byte(target), "120000"
	case info.Mode().IsRegular():
		if info.Size() > maxFilePreview {
			return "", 0, diffTooLarge
		}
		file, err := root.Open(local)
		if err != nil {
			return "", 0, err
		}
		defer file.Close()
		current, err := file.Stat()
		if err != nil {
			return "", 0, err
		}
		if !current.Mode().IsRegular() || !os.SameFile(info, current) {
			return "", 0, problem{422, "file_unavailable", "The file changed while the diff was read"}
		}
		content, err = io.ReadAll(io.LimitReader(file, maxFilePreview+1))
		if err != nil {
			return "", 0, err
		}
		if len(content) > maxFilePreview {
			return "", 0, diffTooLarge
		}
		if current.Mode().Perm()&0100 != 0 {
			mode = "100755"
		}
	default:
		return "", 0, problem{422, "file_unavailable", "Only regular files and symbolic links can be shown in a diff"}
	}
	oldPath, newPath := "a/"+name, "b/"+name
	if strings.ContainsAny(name, "\t\n\r\\\"") {
		oldPath, newPath = strconv.Quote(oldPath), strconv.Quote(newPath)
	}
	var patch strings.Builder
	fmt.Fprintf(&patch, "diff --git %s %s\nnew file mode %s\n", oldPath, newPath, mode)
	if len(content) == 0 {
		return patch.String(), 0, nil
	}
	text := string(content)
	if !utf8.ValidString(text) || strings.ContainsRune(text, 0) {
		fmt.Fprintf(&patch, "Binary files /dev/null and %s differ\n", newPath)
		return patch.String(), 0, nil
	}
	lines := strings.Split(strings.TrimSuffix(text, "\n"), "\n")
	fmt.Fprintf(&patch, "--- /dev/null\n+++ %s\n@@ -0,0 +1,%d @@\n", newPath, len(lines))
	for _, line := range lines {
		fmt.Fprintf(&patch, "+%s\n", line)
	}
	if !strings.HasSuffix(text, "\n") {
		patch.WriteString("\\ No newline at end of file\n")
	}
	return patch.String(), len(lines), nil
}
