package memory

import (
	"context"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"sync"

	"github.com/knights-analytics/hugot"
	"github.com/knights-analytics/hugot/pipelines"
)

var ErrNotReady = errors.New("memory embedder is still loading")

// ModelURL serves the int8 export: 118 MB on disk and about 600 MB resident, cosine 0.997 against fp32.
const ModelURL = "https://huggingface.co/Xenova/multilingual-e5-small/resolve/main/"

const modelFile = "model_quantized.onnx"

var modelFiles = []string{modelFile, "tokenizer.json", "config.json", "tokenizer_config.json", "special_tokens_map.json"}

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

	mu       sync.Mutex
	started  bool
	err      error
	session  *hugot.Session
	pipeline *pipelines.FeatureExtractionPipeline
	run      sync.Mutex
}

func NewLocal(dir string) *Local { return &Local{Dir: dir, URL: ModelURL} }

// Installed reports whether every model file is on disk.
func (l *Local) Installed() bool {
	for _, f := range modelFiles {
		if _, err := os.Stat(filepath.Join(l.Dir, f)); err != nil {
			return false
		}
	}
	return true
}

// Start downloads the model if missing and loads it in the background; Embed returns ErrNotReady until then.
func (l *Local) Start(ctx context.Context) {
	l.mu.Lock()
	if l.started {
		l.mu.Unlock()
		return
	}
	l.started = true
	l.mu.Unlock()
	go func() {
		err := l.load(ctx)
		l.mu.Lock()
		l.err = err
		l.mu.Unlock()
		if err == nil && l.OnReady != nil {
			l.OnReady()
		}
	}()
}

func (l *Local) Err() error {
	l.mu.Lock()
	defer l.mu.Unlock()
	return l.err
}

func (l *Local) Close() {
	l.mu.Lock()
	defer l.mu.Unlock()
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
	l.session, l.pipeline = session, p
	l.mu.Unlock()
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
		if err := fetch(ctx, l.URL+remotePath(f), path); err != nil {
			return fmt.Errorf("download %s: %w", f, err)
		}
	}
	return nil
}

func fetch(ctx context.Context, url, path string) error {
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
	n, err := io.Copy(out, resp.Body)
	if cerr := out.Close(); err == nil {
		err = cerr
	}
	if err == nil && resp.ContentLength >= 0 && n != resp.ContentLength {
		err = io.ErrUnexpectedEOF
	}
	if err != nil {
		os.Remove(path + ".part")
		return err
	}
	return os.Rename(path+".part", path)
}

func (l *Local) embed(ctx context.Context, prefix, text string) ([]float32, error) {
	l.mu.Lock()
	p := l.pipeline
	l.mu.Unlock()
	if p == nil {
		return nil, ErrNotReady
	}
	l.run.Lock()
	defer l.run.Unlock()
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
