package handlers

import (
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestWorkbenchReadsWorktreeFilesAndDiff(t *testing.T) {
	_, call := newAPI(t)
	space := call("POST", "/spaces", object{"name": "Editor fixture"}, 201)
	home, err := os.UserHomeDir()
	if err != nil {
		t.Fatal(err)
	}
	repo := fixtureRepo(t, "git")
	relativeRepo, err := filepath.Rel(home, repo)
	if err != nil {
		t.Fatal(err)
	}
	source := call("POST", "/spaces/"+stringValue(space["id"])+"/sources", object{
		"kind": "repo", "name": "repo", "path": "~/" + filepath.ToSlash(relativeRepo), "base_branch": "HEAD",
	}, 201)
	if source["path"] != repo {
		t.Fatalf("resolved repository path: %v", source["path"])
	}
	if source["base_branch"] != "main" {
		t.Fatalf("detected base branch: %v", source["base_branch"])
	}
	tree := call("POST", "/sources/"+stringValue(source["id"])+"/worktrees", object{"branch": "editor"}, 201)
	endpoint := "/worktrees/" + stringValue(tree["id"])
	root := stringValue(tree["path"])
	if err := os.WriteFile(filepath.Join(root, "probe.txt"), []byte("updated text\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(filepath.Join(root, "nested"), 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "nested", " name.txt"), []byte("nested\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(filepath.Join(t.TempDir(), "private.txt"), filepath.Join(root, "link")); err != nil {
		t.Fatal(err)
	}
	items := call("GET", endpoint+"/files?path=nested", nil, 200)["entries"].([]any)
	if len(items) != 1 || items[0].(map[string]any)["name"] != " name.txt" {
		t.Fatalf("unexpected directory entries: %v", items)
	}
	for name, want := range map[string]string{"probe.txt": "updated text\n", "nested/ name.txt": "nested\n"} {
		file := call("GET", endpoint+"/file?path="+url.QueryEscape(name), nil, 200)
		if file["content"] != want {
			t.Fatalf("%s: %+v", name, file)
		}
	}
	call("GET", endpoint+"/file?path=../private.txt", nil, 400)
	call("GET", endpoint+"/file?path=link", nil, 422)
	call("GET", endpoint+"/file?path=.git", nil, 404)
	for name, data := range map[string]string{".gitignore": "ignored.txt\n", "ignored.txt": "ignored contents", "image.bin": "\x00", "empty": ""} {
		if err := os.WriteFile(filepath.Join(root, name), []byte(data), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	diff := call("GET", endpoint+"/diff", nil, 200)
	files := make(map[string]map[string]any)
	for _, item := range diff["files"].([]any) {
		file := item.(map[string]any)
		files[stringValue(file["path"])] = file
	}
	if len(files) != 6 || files["ignored.txt"] != nil || diff["added"] != float64(4) {
		t.Fatalf("unexpected diff: %v", diff)
	}
	for name, patch := range map[string]string{
		"probe.txt": "+updated text", "nested/ name.txt": "+nested",
		"image.bin": "Binary files", "link": "new file mode 120000", "empty": "new file mode 100644",
	} {
		if !strings.Contains(stringValue(files[name]["patch"]), patch) {
			t.Fatalf("%s: expected %q in %v", name, patch, files[name])
		}
	}
	if files["nested/ name.txt"]["change"] != "A" || files["probe.txt"]["change"] != "M" {
		t.Fatalf("incorrect file status: %v", files)
	}
}
