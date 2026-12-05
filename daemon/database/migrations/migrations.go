package migrations

import (
	_ "embed"
)

//go:embed 001_m1.sql
var initial string

func Initial() string { return initial }
