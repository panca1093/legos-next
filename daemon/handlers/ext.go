package handlers

// Contract for the M2.6 and rows 8-10 workstreams. Each stub below is owned by one
// workstream and is replaced in its own file; do not move these signatures.

type telemetryState struct{} // owner: row 10, file handlers/telemetry.go

func (d *Server) initTelemetry()                                        {} // row 10
func (d *Server) registerTelemetry(handle func(string, bool, endpoint)) {} // row 10

// recordActivity writes one activity row for a state change. Row 10 implements it;
// actor is "you", "agent:<id>" or "daemon". Call sites are added by row 10.
func (d *Server) recordActivity(spaceID, actor, action, entity, entityID string, data object) {}
