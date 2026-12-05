package handlers

// Contract for the M2.6 and rows 8-10 workstreams. Each stub below is owned by one
// workstream and is replaced in its own file; do not move these signatures.

type memoryState struct{} // owner: row 8,  file handlers/memory.go

func (d *Server) initMemory()                                        {} // row 8
func (d *Server) registerMemory(handle func(string, bool, endpoint)) {} // row 8

// retrieveNotes returns saved memory notes to prepend to a turn prompt. Row 8 implements it;
// it returns nil when the agent has memory off. Called once where the turn prompt is composed.
func (d *Server) retrieveNotes(spaceID, agentID, text string) []string { return nil }
