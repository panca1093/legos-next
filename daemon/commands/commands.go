package commands

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"path/filepath"

	"factory/bootstrap"
	"factory/internal/acp"
	"factory/internal/store"
)

func Run(ctx context.Context, args []string) error {
	if len(args) == 0 {
		return errors.New("usage: factory init | doctor | migrate | serve | pair | engine:test <claude|codex|antigravity>")
	}
	switch args[0] {
	case "init":
		return runInit(ctx, args[1:])
	case "doctor":
		return runDoctor(ctx, args[1:])
	}
	if args[0] == "engine:test" {
		if len(args) < 2 {
			return errors.New("usage: factory engine:test <claude|codex|antigravity|pi> [-executable path]")
		}
		flags := flag.NewFlagSet("engine:test", flag.ContinueOnError)
		override := flags.String("executable", "", "adapter executable for this probe")
		if err := flags.Parse(args[2:]); err != nil {
			return err
		}
		if flags.NArg() != 0 {
			return errors.New("unexpected engine:test arguments")
		}
		probePresets := append(append([]acp.Engine(nil), acp.Presets...), acp.Engine{Key: "pi", Name: "Pi", Command: "pi-acp"})
		for _, preset := range probePresets {
			if preset.Key == args[1] {
				if *override != "" {
					preset.Command = *override
				}
				result, err := acp.Probe(ctx, preset)
				if err != nil {
					return err
				}
				fmt.Println(string(acp.Raw(result)))
				return nil
			}
		}
		return errors.New("unknown engine")
	}
	if args[0] != "migrate" && args[0] != "serve" && args[0] != "pair" {
		return fmt.Errorf("unknown command %q", args[0])
	}
	flags := flag.NewFlagSet(args[0], flag.ContinueOnError)
	data := flags.String("data", "", "daemon data directory (default ./.factory if present, else ~/.legos)")
	port := flags.Int("port", 7420, "loopback HTTP port")
	var enginePath string
	if args[0] == "serve" {
		flags.StringVar(&enginePath, "engines", "", "path to a host-managed custom engine JSON file")
	}
	if err := flags.Parse(args[1:]); err != nil {
		return err
	}
	if flags.NArg() != 0 {
		return errors.New("unexpected command arguments")
	}
	explicit := map[string]bool{}
	flags.Visit(func(f *flag.Flag) { explicit[f.Name] = true })
	root, err := resolveDataDir(*data, ".factory")
	if err != nil {
		return err
	}
	if *port, err = configPort(root, *port, explicit["port"]); err != nil {
		return err
	}
	db, err := store.Open(filepath.Join(root, "legos.db"))
	if err != nil {
		return err
	}
	defer db.Close()
	if args[0] == "pair" {
		code, _, err := db.NewPairingCode("cli")
		if err != nil {
			return err
		}
		fmt.Println("Pairing code (10 minutes):", code)
		return nil
	}
	if args[0] == "migrate" {
		var vecVersion string
		if err := db.QueryRow("SELECT vec_version()").Scan(&vecVersion); err != nil {
			return err
		}
		fmt.Println("M1 schema ready, sqlite-vec", vecVersion)
		return nil
	}
	engines, err := acp.LoadEngines(enginePath)
	if err != nil {
		return fmt.Errorf("load engines: %w", err)
	}
	return bootstrap.Serve(ctx, db, root, *port, engines)
}
