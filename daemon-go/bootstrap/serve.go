package bootstrap

import (
	"context"
	"errors"
	"fmt"
	"net"
	"net/http"
	"os"
	"time"

	"factory/handlers"
	"factory/internal/acp"
	"factory/internal/store"
	"factory/routes"
)

func Serve(ctx context.Context, db *store.Store, root string, port int, engines []acp.Engine) error {
	d := handlers.New(ctx, db, root, engines)
	defer d.Close()
	if err := d.RecoverPermissions(); err != nil {
		return err
	}
	handler, err := routes.New(d.Register)
	if err != nil {
		return err
	}
	server := &http.Server{Handler: handler, ReadHeaderTimeout: 5 * time.Second}
	listener, err := net.Listen("tcp4", fmt.Sprintf("127.0.0.1:%d", port))
	if err != nil {
		return err
	}
	defer listener.Close()
	d.MCPURL = "http://" + listener.Addr().String() + "/mcp"
	code, _, err := d.NewPairingCode("daemon")
	if err != nil {
		return err
	}
	d.RecoverIssues()
	d.StartMemory()
	d.StartRetention()
	d.StartRoutines()
	fmt.Fprintf(os.Stderr, "Legos listening at http://%s\nPairing code (10 minutes): %s\n", listener.Addr(), code)
	exited := make(chan error, 1)
	go func() { exited <- server.Serve(listener) }()
	select {
	case err = <-exited:
	case <-ctx.Done():
		shutdown, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		err = server.Shutdown(shutdown)
		cancel()
	}
	if errors.Is(err, http.ErrServerClosed) {
		return nil
	}
	return err
}
