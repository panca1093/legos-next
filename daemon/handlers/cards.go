package handlers

// cardAnswerer lets plain text answer an open card ("go", "merge it"). It answers only when exactly one open card
// of its kind accepts the text. It runs with d.mu held and inside the HTTP request: do the DB transition, then
// start slow work in a goroutine.
type cardAnswerer func(session, text, device string) (card string, answered bool, err error)

// registerCardAnswerer is called from a slice's init function.
func (d *Server) registerCardAnswerer(a cardAnswerer) { d.cardAnswerers = append(d.cardAnswerers, a) }
