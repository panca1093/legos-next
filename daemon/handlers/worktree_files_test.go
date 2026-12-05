package handlers

import (
	"net/url"
	"os"
	"path/filepath"
	"testing"
)

func TestWorkbenchReadsWorktreeFilesAndDiff(t *testing.T) {
	_, call := newAPI(t)
	space := call("POST", "/spaces", object{"name": "Editor fixture"}, 201)
	source := call("POST", "/spaces/"+stringValue(space["id"])+"/sources", object{
		"kind": "repo", "name": "repo", "path": fixtureRepo(t, "git"), "base_branch": "HEAD",
	}, 201)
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
	diff := call("GET", endpoint+"/diff", nil, 200)
	files := diff["files"].([]any)
	if len(files) != 1 || files[0].(map[string]any)["path"] != "probe.txt" || diff["added"] != float64(1) {
		t.Fatalf("unexpected diff: %v", diff)
	}
}
