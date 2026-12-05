// Package memory embeds and retrieves memory notes (docs/04-skeleton.md §3.10).
package memory

import (
	"bytes"
	"context"
	"database/sql"
	"encoding/json"
	"fmt"
	"hash/fnv"
	"math"
	"net/http"
	"os"
	"slices"
	"strings"
	"time"

	vec "github.com/asg017/sqlite-vec-go-bindings/cgo"
)

const Dims, TopK = 384, 8

type Embedder interface {
	Embed(ctx context.Context, text string) ([]float32, error)
}

type Ollama struct{ URL, Model string }

func NewOllama() Ollama {
	url := os.Getenv("LEGOS_OLLAMA_URL")
	if url == "" {
		url = "http://127.0.0.1:11434"
	}
	return Ollama{URL: url, Model: "all-minilm:22m"}
}

func (o Ollama) Embed(ctx context.Context, text string) ([]float32, error) {
	ctx, cancel := context.WithTimeout(ctx, 3*time.Second)
	defer cancel()
	payload, _ := json.Marshal(map[string]string{"model": o.Model, "prompt": text})
	req, err := http.NewRequestWithContext(ctx, "POST", strings.TrimRight(o.URL, "/")+"/api/embeddings", bytes.NewReader(payload))
	if err != nil {
		return nil, err
	}
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	var out struct {
		Embedding []float32 `json:"embedding"`
	}
	if resp.StatusCode != 200 || json.NewDecoder(resp.Body).Decode(&out) != nil || len(out.Embedding) != Dims {
		return nil, fmt.Errorf("ollama embeddings: status %d, %d dims", resp.StatusCode, len(out.Embedding))
	}
	return out.Embedding, nil
}

// Fake is a deterministic bag-of-words embedder: texts sharing words land close together.
type Fake struct{}

func (Fake) Embed(_ context.Context, text string) ([]float32, error) {
	v := make([]float32, Dims)
	for _, word := range strings.FieldsFunc(strings.ToLower(text), func(r rune) bool { return !(r >= 'a' && r <= 'z' || r >= '0' && r <= '9') }) {
		h := fnv.New32a()
		h.Write([]byte(word))
		v[h.Sum32()%Dims]++
	}
	var norm float64
	for _, x := range v {
		norm += float64(x * x)
	}
	if norm == 0 {
		v[0], norm = 1, 1
	}
	for i := range v {
		v[i] /= float32(math.Sqrt(norm))
	}
	return v, nil
}

type Execer interface {
	Exec(query string, args ...any) (sql.Result, error)
}

func Index(db Execer, rowid int64, scopeKey string, v []float32) error {
	blob, err := vec.SerializeFloat32(v)
	if err != nil {
		return err
	}
	_, err = db.Exec("INSERT INTO memory_vec(note_id,scope_key,embedding) VALUES(?,?,?)", rowid, scopeKey, blob)
	return err
}

func Unindex(db Execer, rowid int64) error {
	_, err := db.Exec("DELETE FROM memory_vec WHERE note_id=?", rowid)
	return err
}

type Note struct{ ID, Title, Body, Scope string }

type hit struct {
	rowid    int64
	distance float64
}

// Retrieve returns pinned notes in scope, then up to k (max TopK) nearest saved notes.
// An unreachable embedder degrades to pinned notes only. Every returned note has its uses incremented.
func Retrieve(ctx context.Context, db *sql.DB, emb Embedder, scopes []string, text string, k int) ([]Note, error) {
	if k < 1 || k > TopK {
		k = TopK
	}
	marks := strings.TrimSuffix(strings.Repeat("?,", len(scopes)), ",")
	args := make([]any, len(scopes))
	for i, s := range scopes {
		args[i] = s
	}
	var saved int
	if err := db.QueryRow("SELECT count(*) FROM memory_notes WHERE state='saved' AND parent IN ("+marks+")", args...).Scan(&saved); err != nil || saved == 0 {
		return nil, err
	}
	notes, seen := []Note{}, map[string]bool{}
	rows, err := db.Query("SELECT id,data FROM memory_notes WHERE state='saved' AND parent IN ("+marks+") AND json_extract(data,'$.pinned')=1 ORDER BY id", args...)
	if err != nil {
		return nil, err
	}
	for rows.Next() {
		if n, ok := scan(rows); ok && !seen[n.ID] {
			seen[n.ID] = true
			notes = append(notes, n)
		}
	}
	if err := rows.Close(); err != nil {
		return nil, err
	}
	if v, err := emb.Embed(ctx, text); err == nil {
		blob, err := vec.SerializeFloat32(v)
		if err != nil {
			return nil, err
		}
		var hits []hit
		for _, scope := range scopes {
			rows, err := db.Query("SELECT note_id,distance FROM memory_vec WHERE embedding MATCH ? AND scope_key=? AND k=? ORDER BY distance", blob, scope, TopK)
			if err != nil {
				return nil, err
			}
			for rows.Next() {
				var h hit
				if err := rows.Scan(&h.rowid, &h.distance); err == nil {
					hits = append(hits, h)
				}
			}
			if err := rows.Close(); err != nil {
				return nil, err
			}
		}
		slices.SortStableFunc(hits, func(a, b hit) int {
			switch {
			case a.distance < b.distance:
				return -1
			case a.distance > b.distance:
				return 1
			}
			return 0
		})
		picked := 0
		for _, h := range hits {
			if picked == k {
				break
			}
			if n, ok := scan(db.QueryRow("SELECT id,data FROM memory_notes WHERE rowid=? AND state='saved'", h.rowid)); ok && !seen[n.ID] {
				seen[n.ID] = true
				notes = append(notes, n)
				picked++
			}
		}
	}
	for _, n := range notes {
		if _, err := db.Exec("UPDATE memory_notes SET data=json_set(data,'$.uses',coalesce(json_extract(data,'$.uses'),0)+1) WHERE id=?", n.ID); err != nil {
			return notes, err
		}
	}
	return notes, nil
}

func scan(row interface{ Scan(...any) error }) (Note, bool) {
	var id, raw string
	if row.Scan(&id, &raw) != nil {
		return Note{}, false
	}
	var data struct {
		Title    string `json:"title"`
		Body     string `json:"body"`
		ScopeKey string `json:"scope_key"`
	}
	if json.Unmarshal([]byte(raw), &data) != nil {
		return Note{}, false
	}
	return Note{ID: id, Title: data.Title, Body: data.Body, Scope: data.ScopeKey}, true
}
