package store

import (
	"database/sql"
	"log/slog"
	"sync/atomic"
	"time"
)

// Writer commits telemetry rows (frames, spans) in batches so engine readers never wait on SQLite.
type Writer struct {
	db      *sql.DB
	log     *slog.Logger
	in      chan func(*sql.Tx) error
	quit    chan struct{}
	done    chan struct{}
	dropped atomic.Int64
}

func NewWriter(db *sql.DB, log *slog.Logger) *Writer {
	w := &Writer{db: db, log: log, in: make(chan func(*sql.Tx) error, 8192), quit: make(chan struct{}), done: make(chan struct{})}
	go w.loop()
	return w
}

// Try never blocks; a full queue drops the row because telemetry is lossy by design.
func (w *Writer) Try(job func(*sql.Tx) error) {
	select {
	case w.in <- job:
	default:
		if w.dropped.Add(1)%1000 == 1 {
			w.log.Warn("telemetry queue full, dropping rows", "dropped", w.dropped.Load())
		}
	}
}

func (w *Writer) Close() {
	close(w.quit)
	<-w.done
}

func (w *Writer) loop() {
	defer close(w.done)
	tick := time.NewTicker(50 * time.Millisecond)
	defer tick.Stop()
	batch := make([]func(*sql.Tx) error, 0, 500)
	flush := func() {
		if len(batch) == 0 {
			return
		}
		if err := w.commit(batch); err != nil {
			w.log.Error("telemetry batch failed", "rows", len(batch), "error", err)
		}
		batch = batch[:0]
	}
	for {
		select {
		case job := <-w.in:
			batch = append(batch, job)
			if len(batch) == cap(batch) {
				flush()
			}
		case <-tick.C:
			flush()
		case <-w.quit:
			for {
				select {
				case job := <-w.in:
					batch = append(batch, job)
				default:
					flush()
					return
				}
			}
		}
	}
}

func (w *Writer) commit(batch []func(*sql.Tx) error) error {
	tx, err := w.db.Begin()
	if err != nil {
		return err
	}
	defer tx.Rollback()
	for _, job := range batch {
		if err := job(tx); err != nil {
			w.log.Error("telemetry row failed", "error", err)
		}
	}
	return tx.Commit()
}
