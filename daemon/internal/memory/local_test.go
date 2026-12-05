package memory

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"testing"

	_ "github.com/mattn/go-sqlite3"
)

func TestDownloadFetchesMissingFilesAndRejectsTruncation(t *testing.T) {
	served := map[string]int{}
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		served[r.URL.Path]++
		w.Header().Set("Content-Length", "10")
		w.Write([]byte("short"))
	}))
	defer srv.Close()
	l := &Local{Dir: t.TempDir(), URL: srv.URL + "/"}
	if err := l.download(context.Background()); err == nil {
		t.Fatal("truncated body accepted")
	}
	if entries, _ := os.ReadDir(l.Dir); len(entries) != 0 {
		t.Fatalf("partial files left behind: %v", entries)
	}
	if served["/onnx/"+modelFile] != 1 {
		t.Fatalf("model path requested: %v", served)
	}

	ok := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { w.Write([]byte("x")) }))
	defer ok.Close()
	l = &Local{Dir: t.TempDir(), URL: ok.URL + "/"}
	if err := l.download(context.Background()); err != nil || !l.Installed() {
		t.Fatalf("download: %v installed=%v", err, l.Installed())
	}
}

func TestEmbedBeforeLoadIsNotReady(t *testing.T) {
	if _, err := NewLocal(t.TempDir()).Embed(context.Background(), "x"); !errors.Is(err, ErrNotReady) {
		t.Fatalf("err = %v", err)
	}
}

// LEGOS_E2E_MODEL_DIR points at a directory holding the files listed in modelFiles.
func TestLocalModelRanksIndonesianAndEnglish(t *testing.T) {
	dir := os.Getenv("LEGOS_E2E_MODEL_DIR")
	if dir == "" {
		t.Skip("LEGOS_E2E_MODEL_DIR not set")
	}
	l := NewLocal(dir)
	if err := l.load(context.Background()); err != nil {
		t.Fatal(err)
	}
	defer l.Close()
	embed := func(f func(context.Context, string) ([]float32, error), s string) []float32 {
		v, err := f(context.Background(), s)
		if err != nil || len(v) != Dims {
			t.Fatalf("embed %q: %v (%d dims)", s, err, len(v))
		}
		return v
	}
	dot := func(a, b []float32) (x float32) {
		for i := range a {
			x += a[i] * b[i]
		}
		return
	}
	q := embed(l.EmbedQuery, "kapan boleh deploy ke production?")
	id := dot(q, embed(l.Embed, "Deploy ke production hanya hari Selasa"))
	en := dot(q, embed(l.Embed, "Production deploys happen on Tuesdays only"))
	food := dot(q, embed(l.Embed, "Resep nasi goreng pakai kecap manis"))
	if !(id > food && en > food) {
		t.Fatalf("ranking id=%.3f en=%.3f food=%.3f", id, en, food)
	}
}
