package handlers

import (
	"database/sql"
	"time"
)

const frameRetention = 14 * 24 * time.Hour

// StartRetention prunes frame metadata older than 14 days now and hourly; frames carry no wall clock,
// so each sweep records the newest frame id and a later sweep deletes up to the mark that has aged out.
func (d *Server) StartRetention() {
	d.workers.Add(1)
	go func() {
		defer d.workers.Done()
		ticker := time.NewTicker(time.Hour)
		defer ticker.Stop()
		for {
			if err := d.pruneFrames(time.Now()); err != nil {
				d.log.Warn("frame retention", "err", err)
			}
			select {
			case <-d.ctx.Done():
				return
			case <-ticker.C:
			}
		}
	}()
}

func (d *Server) pruneFrames(now time.Time) error {
	cutoff := now.Add(-frameRetention).Unix()
	return d.transaction(func(tx *sql.Tx) error {
		if _, err := tx.Exec("INSERT OR REPLACE INTO frame_marks(at,max_id) SELECT ?, COALESCE(MAX(id),0) FROM frames", now.Unix()); err != nil {
			return err
		}
		var mark sql.NullInt64
		if err := tx.QueryRow("SELECT max_id FROM frame_marks WHERE at<=? ORDER BY at DESC LIMIT 1", cutoff).Scan(&mark); err != nil && err != sql.ErrNoRows {
			return err
		}
		if !mark.Valid {
			return nil
		}
		if _, err := tx.Exec("DELETE FROM frames WHERE id<=?", mark.Int64); err != nil {
			return err
		}
		_, err := tx.Exec("DELETE FROM frame_marks WHERE at<(SELECT MAX(at) FROM frame_marks WHERE at<=?)", cutoff)
		return err
	})
}
