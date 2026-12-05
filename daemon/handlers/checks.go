package handlers

// Slice 7c owns this file. Register routes in registerChecks and wire dependencies in initChecks.

func (d *Server) initChecks() {}

func (d *Server) registerChecks(handle func(pattern string, auth bool, next endpoint)) {}
