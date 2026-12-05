package handlers

// Contract for the M2.6 and rows 8-10 workstreams. Each stub below is owned by one
// workstream and is replaced in its own file; do not move these signatures.

type agentChatState struct{} // owner: 2.6.2, file handlers/agentchat.go
type memoryState struct{}    // owner: row 8,  file handlers/memory.go
type telemetryState struct{} // owner: row 10, file handlers/telemetry.go

func (d *Server) initAgentChat()                                        {} // 2.6.2
func (d *Server) registerAgentChat(handle func(string, bool, endpoint)) {} // 2.6.2
func (d *Server) initMemory()                                           {} // row 8
func (d *Server) registerMemory(handle func(string, bool, endpoint))    {} // row 8
func (d *Server) initTelemetry()                                        {} // row 10
func (d *Server) registerTelemetry(handle func(string, bool, endpoint)) {} // row 10

// retrieveNotes returns saved memory notes to prepend to a turn prompt. Row 8 implements it;
// it returns nil when the agent has memory off. Called once where the turn prompt is composed.
func (d *Server) retrieveNotes(spaceID, agentID, text string) []string { return nil }

// recordActivity writes one activity row for a state change. Row 10 implements it;
// actor is "you", "agent:<id>" or "daemon". Call sites are added by row 10.
func (d *Server) recordActivity(spaceID, actor, action, entity, entityID string, data object) {}
