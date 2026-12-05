package handlers

// Slice 7a owns this file. Register routes in registerGoals and wire dependencies in initGoals.

func (d *Server) initGoals() {}

func (d *Server) registerGoals(handle func(pattern string, auth bool, next endpoint)) {}
