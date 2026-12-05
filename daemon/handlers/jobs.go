package handlers

// Slice 7b owns this file. Register routes in registerJobs and wire dependencies in initJobs.

func (d *Server) initJobs() {}

func (d *Server) registerJobs(handle func(pattern string, auth bool, next endpoint)) {}
