package storage

import (
	"bytes"
	"context"
	"database/sql"
	"encoding/json"
	"fmt"
	"net/http"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"testing"
	"time"

	vec "github.com/asg017/sqlite-vec-go-bindings/cgo"
	_ "github.com/mattn/go-sqlite3"
	"go.laravel.com/db"
	laravelsqlite "go.laravel.com/db/sqlite"
)

func TestLaravelSQLite(t *testing.T) {
	ctx := context.Background()
	filename := filepath.Join(t.TempDir(), "laravel.db")
	pool, dialect, err := laravelsqlite.Driver.Open(db.Config{URL: "sqlite:" + filename})
	if err != nil {
		t.Fatal(err)
	}
	defer pool.Close()
	if dialect != db.SQLite {
		t.Fatalf("unexpected dialect %v", dialect)
	}
	checkWAL(t, pool)
	var version string
	err = pool.QueryRowContext(ctx, "SELECT vec_version()").Scan(&version)
	if err == nil {
		t.Logf("Laravel SQLite exposes sqlite-vec %s", version)
	} else if strings.Contains(err.Error(), "no such function: vec_version") {
		t.Log("stock Laravel SQLite pool does not register vec_version()")
	} else {
		t.Fatal(err)
	}
}

func TestVectorMigrationAndPool(t *testing.T) {
	pool := vectorPool(t)
	checkWAL(t, pool)
	ctx := context.Background()
	first, err := pool.Conn(ctx)
	if err != nil {
		t.Fatal(err)
	}
	defer first.Close()
	second, err := pool.Conn(ctx)
	if err != nil {
		t.Fatal(err)
	}
	defer second.Close()

	for i, conn := range []*sql.Conn{first, second} {
		var version string
		if err := conn.QueryRowContext(ctx, "SELECT vec_version()").Scan(&version); err != nil {
			t.Fatalf("pool connection %d: %v", i+1, err)
		}
		t.Logf("pool connection %d exposes %s", i+1, version)
	}
}

func BenchmarkScopedTopEight(b *testing.B) {
	benchmarkScopedTopEight(b, nil)
}

func BenchmarkLocalEmbeddingAndTopEight(b *testing.B) {
	if os.Getenv("LEGOS_BENCH_LOCAL_EMBEDDING") != "1" {
		b.Skip("start the local embedding fixture before running this benchmark")
	}
	client := &http.Client{Timeout: 5 * time.Second}
	defer client.CloseIdleConnections()
	query := func() []byte {
		payload := []byte(`{"model":"all-minilm:22m","input":"Where should the payments health check be registered?"}`)
		response, err := client.Post("http://127.0.0.1:19434/api/embed", "application/json", bytes.NewReader(payload))
		if err != nil {
			b.Fatal(err)
		}
		defer response.Body.Close()
		if response.StatusCode != http.StatusOK {
			b.Fatal(response.Status)
		}
		var result struct{ Embeddings []json.RawMessage }
		if err := json.NewDecoder(response.Body).Decode(&result); err != nil || len(result.Embeddings) != 1 {
			b.Fatal(fmt.Errorf("invalid embedding response: %v", err))
		}
		return result.Embeddings[0]
	}
	query()
	benchmarkScopedTopEight(b, query)
}

func benchmarkScopedTopEight(b *testing.B, embed func() []byte) {
	pool := vectorPool(b)
	tx, err := pool.Begin()
	if err != nil {
		b.Fatal(err)
	}
	defer tx.Rollback()
	stmt, err := tx.Prepare("INSERT INTO memory_vec(rowid, scope, embedding) VALUES (?, ?, ?)")
	if err != nil {
		b.Fatal(err)
	}
	defer stmt.Close()

	for i := range 5000 {
		values := make([]float32, 384)
		for j := range values {
			values[j] = float32((i*31+j*17)%997) / 997
		}
		payload, err := json.Marshal(values)
		if err != nil {
			b.Fatal(err)
		}
		scope := "space-3"
		if i%10 == 0 {
			scope = "outside"
		}
		if _, err := stmt.Exec(i+1, scope, string(payload)); err != nil {
			b.Fatal(err)
		}
	}
	if err := tx.Commit(); err != nil {
		b.Fatal(err)
	}
	query, err := json.Marshal(make([]float32, 384))
	if err != nil {
		b.Fatal(err)
	}
	samples := make([]time.Duration, b.N)
	b.ResetTimer()
	for i := range b.N {
		start := time.Now()
		if embed != nil {
			query = embed()
		}
		rows, err := pool.Query(
			"SELECT rowid FROM memory_vec WHERE embedding MATCH ? AND scope = ? AND k = 8 ORDER BY distance",
			string(query), "space-3",
		)
		if err != nil {
			b.Fatal(err)
		}
		count := 0
		for rows.Next() {
			var id int
			if err := rows.Scan(&id); err != nil {
				rows.Close()
				b.Fatal(err)
			}
			if (id-1)%10 == 0 {
				b.Errorf("out-of-scope row %d", id)
			}
			count++
		}
		err = rows.Err()
		rows.Close()
		if err != nil || count != 8 {
			b.Fatalf("top-8 query returned %d rows: %v", count, err)
		}
		samples[i] = time.Since(start)
	}
	b.StopTimer()
	sort.Slice(samples, func(i, j int) bool { return samples[i] < samples[j] })
	p95 := samples[(95*len(samples)+99)/100-1]
	b.ReportMetric(float64(p95)/float64(time.Millisecond), "p95_ms")
}

func vectorPool(t testing.TB) *sql.DB {
	t.Helper()
	vec.Auto()
	pool, err := sql.Open("sqlite3", filepath.Join(t.TempDir(), "vectors.db")+"?_journal_mode=WAL&_foreign_keys=on&_busy_timeout=5000")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { pool.Close() })
	pool.SetMaxOpenConns(2)

	for range 2 {
		tx, err := pool.Begin()
		if err != nil {
			t.Fatal(err)
		}
		_, err = tx.Exec(`
			CREATE TABLE IF NOT EXISTS spaces (id TEXT PRIMARY KEY);
			CREATE TABLE IF NOT EXISTS memory_notes (
				id INTEGER PRIMARY KEY,
				space_id TEXT REFERENCES spaces(id),
				body TEXT NOT NULL
			);
			CREATE VIRTUAL TABLE IF NOT EXISTS memory_vec USING vec0(
				scope TEXT partition key, embedding FLOAT[384]
			);
		`)
		if err != nil {
			tx.Rollback()
			t.Fatal(err)
		}
		if err := tx.Commit(); err != nil {
			t.Fatal(err)
		}
	}
	return pool
}

func checkWAL(t *testing.T, pool *sql.DB) {
	t.Helper()
	var mode string
	if err := pool.QueryRow("PRAGMA journal_mode").Scan(&mode); err != nil {
		t.Fatal(err)
	}
	if mode != "wal" {
		t.Fatalf("expected WAL, got %q", mode)
	}
}
