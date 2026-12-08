package memory

import (
	"context"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"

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
	xSum := "2d711642b726b04401627ca9fbac32f5c8530fb1903cc4db02258717921a4881"
	sums := map[string]string{}
	for _, f := range modelFiles {
		sums[f] = xSum
	}
	l = &Local{Dir: t.TempDir(), URL: ok.URL + "/", SHA256: sums}
	if err := l.download(context.Background()); err != nil || !l.Installed() {
		t.Fatalf("download: %v installed=%v", err, l.Installed())
	}
}

func TestDownloadRejectsChecksumMismatchAndOversize(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { w.Write([]byte("tampered")) }))
	defer srv.Close()
	l := &Local{Dir: t.TempDir(), URL: srv.URL + "/", SHA256: map[string]string{}}
	if err := l.download(context.Background()); err == nil || !strings.Contains(err.Error(), "sha256") {
		t.Fatalf("mismatch accepted: %v", err)
	}
	if entries, _ := os.ReadDir(l.Dir); len(entries) != 0 {
		t.Fatalf("files left behind: %v", entries)
	}
	path := filepath.Join(t.TempDir(), "f")
	if err := fetch(context.Background(), srv.URL, path, "", 4); err == nil || !strings.Contains(err.Error(), "exceeds") {
		t.Fatalf("oversize accepted: %v", err)
	}
	if _, err := os.Stat(path + ".part"); err == nil {
		t.Fatal("part file left behind")
	}
}

func TestEmbedAfterCloseFails(t *testing.T) {
	l := NewLocal(t.TempDir())
	l.Close()
	if _, err := l.Embed(context.Background(), "x"); !errors.Is(err, ErrClosed) {
		t.Fatalf("err = %v", err)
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

func TestInstalledModelLoadsOnFirstEmbedNotOnStart(t *testing.T) {
	dir := t.TempDir()
	for _, f := range modelFiles {
		path := filepath.Join(dir, f)
		os.MkdirAll(filepath.Dir(path), 0o700)
		os.WriteFile(path, []byte("x"), 0o600)
	}
	l := NewLocal(dir)
	l.Start(context.Background())
	if l.loading != nil || l.Err() != nil {
		t.Fatal("Start loaded an installed model")
	}
	if _, err := l.Embed(context.Background(), "x"); !errors.Is(err, ErrNotReady) || l.Err() == nil {
		t.Fatalf("Embed did not trigger a load: err=%v loadErr=%v", err, l.Err())
	}
}

func TestLocalModelUnloadsWhenIdleAndReloads(t *testing.T) {
	dir := os.Getenv("LEGOS_E2E_MODEL_DIR")
	if dir == "" {
		t.Skip("LEGOS_E2E_MODEL_DIR not set")
	}
	var ready atomic.Int32
	l := NewLocal(dir)
	l.IdleAfter, l.OnReady = 300*time.Millisecond, func() { ready.Add(1) }
	defer l.Close()
	l.Start(context.Background())
	loaded := func() bool { l.mu.Lock(); defer l.mu.Unlock(); return l.pipeline != nil }
	if loaded() {
		t.Fatal("model loaded before first use")
	}
	for i := range 2 {
		if v, err := l.Embed(context.Background(), "halo"); err != nil || len(v) != Dims {
			t.Fatalf("embed %d: %v", i, err)
		}
		deadline := time.Now().Add(5 * time.Second)
		for loaded() && time.Now().Before(deadline) {
			time.Sleep(50 * time.Millisecond)
		}
		if loaded() {
			t.Fatalf("model still loaded after idle (round %d)", i)
		}
	}
	if ready.Load() != 2 {
		t.Fatalf("OnReady fired %d times, want 2", ready.Load())
	}
}

func TestFirstEmbedWaitsForOnReadyBackfill(t *testing.T) {
	dir := os.Getenv("LEGOS_E2E_MODEL_DIR")
	if dir == "" {
		t.Skip("LEGOS_E2E_MODEL_DIR not set")
	}
	var backfilled atomic.Bool
	l := NewLocal(dir)
	l.OnReady = func() { time.Sleep(300 * time.Millisecond); backfilled.Store(true) }
	defer l.Close()
	l.Start(context.Background())
	if _, err := l.EmbedQuery(context.Background(), "halo"); err != nil {
		t.Fatal(err)
	}
	if !backfilled.Load() {
		t.Fatal("first lookup returned before OnReady finished indexing")
	}
}

func TestInferenceTimeDoesNotCountAsIdle(t *testing.T) {
	dir := os.Getenv("LEGOS_E2E_MODEL_DIR")
	if dir == "" {
		t.Skip("LEGOS_E2E_MODEL_DIR not set")
	}
	text := strings.Repeat("deploy ke production hanya hari Selasa. ", 40)
	l := NewLocal(dir)
	l.IdleAfter = 20 * time.Millisecond
	defer l.Close()
	l.Start(context.Background())
	start := time.Now()
	if _, err := l.Embed(context.Background(), text); err != nil {
		t.Fatal(err)
	}
	if took := time.Since(start); took < 4*l.IdleAfter {
		t.Skipf("inference took %v, too fast to outlast IdleAfter", took)
	}
	time.Sleep(l.IdleAfter / 2)
	l.mu.Lock()
	loaded := l.pipeline != nil
	l.mu.Unlock()
	if !loaded {
		t.Fatal("model unloaded right after a long inference finished")
	}
}

func TestFailedLoadOfInstalledModelIsRetriedAfterBackoff(t *testing.T) {
	dir := t.TempDir()
	for _, f := range modelFiles {
		path := filepath.Join(dir, f)
		os.MkdirAll(filepath.Dir(path), 0o700)
		os.WriteFile(path, []byte("x"), 0o600)
	}
	l := NewLocal(dir)
	l.RetryAfter = 50 * time.Millisecond
	l.Start(context.Background())
	attempt := func() time.Time {
		if _, err := l.Embed(context.Background(), "x"); !errors.Is(err, ErrNotReady) {
			t.Fatalf("err = %v", err)
		}
		l.mu.Lock()
		defer l.mu.Unlock()
		return l.failedAt
	}
	first := attempt()
	if again := attempt(); !again.Equal(first) {
		t.Fatal("load retried before the backoff elapsed")
	}
	time.Sleep(80 * time.Millisecond)
	if later := attempt(); !later.After(first) {
		t.Fatal("load not retried after the backoff")
	}
}

func TestEmbedDoesNotWaitWhileModelDownloads(t *testing.T) {
	release := make(chan struct{})
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { <-release }))
	defer srv.Close()
	defer close(release)
	l := &Local{Dir: t.TempDir(), URL: srv.URL + "/", SHA256: map[string]string{}}
	defer l.Close()
	l.Start(context.Background())
	start := time.Now()
	if _, err := l.Embed(context.Background(), "x"); !errors.Is(err, ErrNotReady) {
		t.Fatalf("err = %v", err)
	}
	if d := time.Since(start); d > time.Second {
		t.Fatalf("Embed blocked %v during a download", d)
	}
}
