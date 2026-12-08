package handlers

import (
	"slices"
	"strings"

	"factory/internal/acp"
)

func (d *Server) engine(id string) (acp.Engine, bool) {
	engine, ok := d.engines[id]
	return engine, ok
}

func (d *Server) engineList() []object {
	items := make([]object, 0, len(d.engines))
	for _, engine := range d.engines {
		items = append(items, engine.API())
	}
	slices.SortFunc(items, func(a, b object) int { return strings.Compare(stringValue(a["id"]), stringValue(b["id"])) })
	return items
}
