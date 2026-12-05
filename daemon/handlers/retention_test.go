package handlers

import (
	"testing"
	"time"
)

func TestPruneFramesDropsOnlyFramesOlderThanFourteenDays(t *testing.T) {
	d, _ := newAPI(t)
	count := func() (n int) {
		_ = d.db.QueryRow("SELECT count(*) FROM frames").Scan(&n)
		return
	}
	add := func(n int) {
		for range n {
			if _, err := d.db.Exec("INSERT INTO frames(session_id,dir,method,bytes,elapsed_ns) VALUES('s','in','m',1,1)"); err != nil {
				t.Fatal(err)
			}
		}
	}
	start := time.Now().Add(-20 * 24 * time.Hour)
	add(3)
	if err := d.pruneFrames(start); err != nil {
		t.Fatal(err)
	}
	add(2)
	if err := d.pruneFrames(start.Add(10 * 24 * time.Hour)); err != nil {
		t.Fatal(err)
	}
	if count() != 5 {
		t.Fatalf("frames pruned too early: %d", count())
	}
	add(1)
	if err := d.pruneFrames(start.Add(15 * 24 * time.Hour)); err != nil {
		t.Fatal(err)
	}
	if count() != 3 {
		t.Fatalf("want the 3 frames newer than the 14-day mark, got %d", count())
	}
}
