package memory

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"runtime/debug"
	"sync"
	"time"

	"github.com/knights-analytics/hugot"
	"github.com/knights-analytics/hugot/pipelines"
)

var ErrClosed = errors.New("memory embedder is closed")

var ErrNotReady = errors.New("memory embedder is still loading")

// ModelURL serves the int8 export: 118 MB on disk and about 600 MB resident, cosine 0.997 against fp32.
const ModelURL = "https://huggingface.co/Xenova/multilingual-e5-small/resolve/761b726dd34fb83930e26aab4e9ac3899aa1fa78/"

const modelFile = "model_quantized.onnx"

var modelFiles = []string{modelFile, "tokenizer.json", "config.json", "tokenizer_config.json", "special_tokens_map.json"}

var modelSHA256 = map[string]string{
	"config.json":             "cb99455288675345e1a4f411438d5d0adbba5fbd3a67ea4fb03c015433b996c1",
	modelFile:                 "f80102d3f2a1229f387d3c81909990d8945513e347b0eab049f7de3c6f98c193",
	"special_tokens_map.json": "d05497f1da52c5e09554c0cd874037a083e1dc1b9cfd48034d1c717f1afc07a7",
	"tokenizer.json":          "0b44a9d7b51c3c62626640cda0e2c2f70fdacdc25bbbd68038369d14ebdf4c39",
	"tokenizer_config.json":   "a1d6bc8734a6f635dc158508bef000f8e2e5a759c7d92f984b2c86e5ff53425b",
}

const maxModelBytes, maxSmallBytes = 130 << 20, 20 << 20

func remotePath(name string) string {
	if name == modelFile {
		return "onnx/" + name
	}
	return name
}

// Local embeds in-process with multilingual-e5-small on hugot's pure-Go backend (no cgo, no daemon).
type Local struct {
	Dir, URL string
	OnReady  func()
	SHA256   map[string]string
	// IdleAfter unloads the model after this long without an embed; zero keeps it loaded.
	IdleAfter time.Duration
	// RetryAfter is how long a failed load of an installed model is not retried; zero never retries.
	RetryAfter time.Duration

	closed   bool
	mu       sync.Mutex
	started  bool
	err      error
	ctx      context.Context
	loading  chan struct{}
	idle     *time.Timer
	lastUse  time.Time
	failedAt time.Time
	session  *hugot.Session
	pipeline *pipelines.FeatureExtractionPipeline
	run      sync.Mutex
}

const (
	DefaultIdleAfter  = 10 * time.Minute
	DefaultRetryAfter = time.Minute
	loadWait          = 10 * time.Second
)

func NewLocal(dir string) *Local {
	return &Local{Dir: dir, URL: ModelURL, SHA256: modelSHA256, IdleAfter: DefaultIdleAfter, RetryAfter: DefaultRetryAfter}
}

// Installed reports whether every model file is on disk.
func (l *Local) Installed() bool {
	for _, f := range modelFiles {
		if _, err := os.Stat(filepath.Join(l.Dir, f)); err != nil {
			return false
		}
	}
	return true
}

// Start enables loading. A missing model is downloaded and loaded now; an installed one loads on the first Embed.
func (l *Local) Start(ctx context.Context) {
	l.mu.Lock()
	defer l.mu.Unlock()
	if l.started {
		return
	}
	l.started, l.ctx = true, ctx
	if !l.Installed() {
		l.loadLocked()
	}
}

// loadLocked starts one background load. OnReady runs after every successful load, before waiters are released, so the first lookup sees notes saved while unloaded.
func (l *Local) loadLocked() chan struct{} {
	if l.loading != nil {
		return l.loading
	}
	done := make(chan struct{})
	l.loading = done
	go func() {
		err := l.load(l.ctx)
		l.mu.Lock()
		l.err, l.loading = err, nil
		if err != nil {
			l.failedAt = time.Now()
		}
		closed := l.closed
		if err == nil && !closed {
			l.lastUse = time.Now()
			l.armIdleLocked(l.IdleAfter)
		}
		l.mu.Unlock()
		if err == nil && !closed && l.OnReady != nil {
			l.OnReady()
		}
		close(done)
	}()
	return done
}

func (l *Local) touch() {
	l.mu.Lock()
	l.lastUse = time.Now()
	l.mu.Unlock()
}

func (l *Local) armIdleLocked(d time.Duration) {
	switch {
	case l.IdleAfter <= 0:
	case l.idle == nil:
		l.idle = time.AfterFunc(d, l.unloadIfIdle)
	default:
		l.idle.Reset(d)
	}
}

func (l *Local) unloadIfIdle() {
	if l.unload() {
		// The Go runtime returns freed memory to the OS lazily; force it so the unload shows in RSS.
		debug.FreeOSMemory()
	}
}

func (l *Local) unload() bool {
	l.run.Lock()
	defer l.run.Unlock()
	l.mu.Lock()
	defer l.mu.Unlock()
	if l.pipeline == nil || l.closed {
		return false
	}
	if rest := l.IdleAfter - time.Since(l.lastUse); rest > 0 {
		l.armIdleLocked(rest)
		return false
	}
	l.session.Destroy()
	l.session, l.pipeline = nil, nil
	return true
}

// ready loads an installed model if it is unloaded and waits up to loadWait; a model still downloading returns ErrNotReady at once.
func (l *Local) ready(ctx context.Context) error {
	l.mu.Lock()
	if l.closed {
		l.mu.Unlock()
		return ErrClosed
	}
	l.lastUse = time.Now()
	if l.pipeline != nil {
		l.mu.Unlock()
		return nil
	}
	if !l.started {
		l.mu.Unlock()
		return ErrNotReady
	}
	if l.err != nil {
		// Only a failed load of an installed model is retried; a failed download needs a restart.
		if l.RetryAfter <= 0 || time.Since(l.failedAt) < l.RetryAfter || !l.Installed() {
			l.mu.Unlock()
			return ErrNotReady
		}
		l.err = nil
	}
	done := l.loadLocked()
	l.mu.Unlock()
	if !l.Installed() {
		return ErrNotReady
	}
	select {
	case <-done:
	case <-ctx.Done():
	case <-time.After(loadWait):
	}
	l.mu.Lock()
	defer l.mu.Unlock()
	if l.pipeline == nil {
		return ErrNotReady
	}
	return nil
}

func (l *Local) Err() error {
	l.mu.Lock()
	defer l.mu.Unlock()
	return l.err
}

func (l *Local) Close() {
	l.run.Lock()
	defer l.run.Unlock()
	l.mu.Lock()
	defer l.mu.Unlock()
	l.closed = true
	if l.idle != nil {
		l.idle.Stop()
	}
	if l.session != nil {
		l.session.Destroy()
		l.session, l.pipeline = nil, nil
	}
}

// Load downloads if needed and loads synchronously. Start is the background form.
func (l *Local) load(ctx context.Context) error {
	if err := l.download(ctx); err != nil {
		return err
	}
	session, err := hugot.NewGoSession(ctx)
	if err != nil {
		return err
	}
	p, err := hugot.NewPipeline(session, hugot.FeatureExtractionConfig{ModelPath: l.Dir, Name: "e5", OnnxFilename: modelFile,
		Options: []hugot.FeatureExtractionOption{pipelines.WithNormalization()}})
	if err != nil {
		session.Destroy()
		return err
	}
	l.mu.Lock()
	defer l.mu.Unlock()
	if l.closed {
		session.Destroy()
		return ErrClosed
	}
	l.session, l.pipeline = session, p
	return nil
}

func (l *Local) download(ctx context.Context) error {
	if err := os.MkdirAll(l.Dir, 0o700); err != nil {
		return err
	}
	for _, f := range modelFiles {
		path := filepath.Join(l.Dir, f)
		if _, err := os.Stat(path); err == nil {
			continue
		}
		if err := fetch(ctx, l.URL+remotePath(f), path, l.SHA256[f], limit(f)); err != nil {
			return fmt.Errorf("download %s: %w", f, err)
		}
	}
	return nil
}

func limit(name string) int64 {
	if name == modelFile {
		return maxModelBytes
	}
	return maxSmallBytes
}

func fetch(ctx context.Context, url, path, wantSum string, max int64) error {
	req, err := http.NewRequestWithContext(ctx, "GET", url, nil)
	if err != nil {
		return err
	}
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	if resp.StatusCode != 200 {
		return fmt.Errorf("status %d", resp.StatusCode)
	}
	out, err := os.OpenFile(path+".part", os.O_CREATE|os.O_WRONLY|os.O_TRUNC, 0o600)
	if err != nil {
		return err
	}
	sum := sha256.New()
	n, err := io.Copy(io.MultiWriter(out, sum), io.LimitReader(resp.Body, max+1))
	if err == nil && n > max {
		err = fmt.Errorf("body exceeds %d bytes", max)
	}
	if cerr := out.Close(); err == nil {
		err = cerr
	}
	if err == nil && resp.ContentLength >= 0 && n != resp.ContentLength {
		err = io.ErrUnexpectedEOF
	}
	if err == nil && hex.EncodeToString(sum.Sum(nil)) != wantSum {
		err = errors.New("sha256 mismatch")
	}
	if err != nil {
		os.Remove(path + ".part")
		return err
	}
	return os.Rename(path+".part", path)
}

func (l *Local) embed(ctx context.Context, prefix, text string) ([]float32, error) {
	if err := l.ready(ctx); err != nil {
		return nil, err
	}
	l.run.Lock()
	defer l.run.Unlock()
	defer l.touch()
	l.mu.Lock()
	p, closed := l.pipeline, l.closed
	l.mu.Unlock()
	if closed {
		return nil, ErrClosed
	}
	if p == nil {
		return nil, ErrNotReady
	}
	out, err := p.RunPipeline(ctx, []string{prefix + text})
	if err != nil {
		return nil, err
	}
	if len(out.Embeddings) != 1 || len(out.Embeddings[0]) != Dims {
		return nil, fmt.Errorf("embedder returned %d vectors", len(out.Embeddings))
	}
	return out.Embeddings[0], nil
}

func (l *Local) Embed(ctx context.Context, text string) ([]float32, error) {
	return l.embed(ctx, "passage: ", text)
}

func (l *Local) EmbedQuery(ctx context.Context, text string) ([]float32, error) {
	return l.embed(ctx, "query: ", text)
}
