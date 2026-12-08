package handlers

import (
	"net/http"
)

func (d *Server) stream(w http.ResponseWriter, r *http.Request, _ string) error {
	return d.hub.Serve(d.ctx, w, r, func() bool {
		_, err := d.authenticate(r)
		return err == nil
	})
}
