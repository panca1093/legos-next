package commands

import (
	"context"
	"crypto/rand"
	"errors"
	"flag"
	"fmt"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"time"

	"factory/internal/acp"
	"factory/internal/memory"
	"factory/internal/store"
)

type detected struct {
	engine        acp.Engine
	path, version string
	installed     bool
}

var installHints = map[string]string{
	"claude-agent-acp": "npm i -g @zed-industries/claude-agent-acp",
	"codex-acp":        "npm i -g @zed-industries/codex-acp",
	"agy":              "install Antigravity",
	"pi-acp":           "npm i -g pi-acp",
}

func detectEngines(ctx context.Context) []detected {
	engines := append(append([]acp.Engine(nil), acp.Presets...), acp.Engine{Key: "pi", Name: "Pi", Command: "pi-acp"})
	out := make([]detected, 0, len(engines))
	for _, e := range engines {
		d := detected{engine: e}
		if path, err := exec.LookPath(e.Command); err == nil {
			d.path, d.installed = path, true
			vctx, cancel := context.WithTimeout(ctx, 3*time.Second)
			raw, _ := exec.CommandContext(vctx, path, "--version").Output()
			cancel()
			d.version = strings.TrimSpace(strings.SplitN(string(raw), "\n", 2)[0])
		}
		out = append(out, d)
	}
	return out
}

func parseDataFlags(name string, args []string, extra func(*flag.FlagSet)) (data string, port int, explicit map[string]bool, err error) {
	flags := flag.NewFlagSet(name, flag.ContinueOnError)
	home := flags.String("home", "", "home directory used for the default data dir")
	dataFlag := flags.String("data", "", "data directory (default <home>/.legos)")
	flags.IntVar(&port, "port", 7420, "loopback HTTP port")
	if extra != nil {
		extra(flags)
	}
	if err = flags.Parse(args); err != nil {
		return
	}
	if flags.NArg() != 0 {
		return "", 0, nil, fmt.Errorf("unexpected %s arguments", name)
	}
	explicit = map[string]bool{}
	flags.Visit(func(f *flag.Flag) { explicit[f.Name] = true })
	if data = *dataFlag; data == "" {
		if *home == "" {
			if *home, err = os.UserHomeDir(); err != nil {
				return
			}
		}
		data = filepath.Join(*home, ".legos")
	}
	data, err = filepath.Abs(data)
	return
}

func runInit(ctx context.Context, args []string) error {
	bind := "loopback"
	data, port, _, err := parseDataFlags("init", args, func(f *flag.FlagSet) { f.StringVar(&bind, "bind", "loopback", "loopback|lan|tailnet") })
	if err != nil {
		return err
	}
	switch bind {
	case "loopback":
	case "lan", "tailnet":
		return fmt.Errorf("--bind %s is not supported yet: TLS and private-network binding are not implemented; use loopback", bind)
	default:
		return fmt.Errorf("unknown bind %q (loopback|lan|tailnet)", bind)
	}
	if err := os.MkdirAll(data, 0o700); err != nil {
		return err
	}
	db, err := store.Open(filepath.Join(data, "legos.db"))
	if err != nil {
		return err
	}
	defer db.Close()
	if err := ensureSecret(filepath.Join(data, "secret.key")); err != nil {
		return err
	}
	engines := detectEngines(ctx)
	if err := writeConfig(filepath.Join(data, "config.toml"), data, port, bind, engines); err != nil {
		return err
	}
	fmt.Println("data dir:", data)
	for _, d := range engines {
		if d.installed {
			fmt.Printf("engine %s: %s %s\n", d.engine.Command, d.path, d.version)
		} else {
			fmt.Printf("engine %s: missing (%s)\n", d.engine.Command, installHints[d.engine.Command])
		}
	}
	code, _, err := db.NewPairingCode("cli")
	if err != nil {
		return err
	}
	fmt.Println("Pairing code (10 minutes):", code)
	return nil
}

func ensureSecret(path string) error {
	file, err := os.OpenFile(path, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o600)
	if errors.Is(err, os.ErrExist) {
		return nil
	}
	if err != nil {
		return err
	}
	defer file.Close()
	key := make([]byte, 32)
	if _, err := rand.Read(key); err != nil {
		return err
	}
	_, err = file.Write(key)
	return err
}

func writeConfig(path, data string, port int, bind string, engines []detected) error {
	var b strings.Builder
	fmt.Fprintf(&b, "data = %q\nport = %d\nbind = %q\n", data, port, bind)
	for _, d := range engines {
		if d.installed {
			fmt.Fprintf(&b, "\n[[engine]]\ncommand = %q\npath = %q\nversion = %q\n", d.engine.Command, d.path, d.version)
		}
	}
	if _, err := os.Stat(path); err == nil {
		return nil
	}
	return os.WriteFile(path, []byte(b.String()), 0o600)
}

func runDoctor(ctx context.Context, args []string) error {
	data, port, explicit, err := parseDataFlags("doctor", args, nil)
	if err != nil {
		return err
	}
	if !explicit["data"] && !explicit["home"] {
		if data, err = resolveDataDir("", ""); err != nil {
			return err
		}
	}
	if port, err = configPort(data, port, explicit["port"]); err != nil {
		return err
	}
	var failures []string
	fail := func(format string, a ...any) { failures = append(failures, fmt.Sprintf(format, a...)) }
	if info, err := os.Stat(data); err != nil {
		fail("data dir %s: %v", data, err)
	} else if info.Mode().Perm() != 0o700 {
		fail("data dir %s: mode %o, want 700", data, info.Mode().Perm())
	} else {
		fmt.Println("ok data dir", data)
	}
	if len(failures) == 0 {
		if db, err := store.Open(filepath.Join(data, "legos.db")); err != nil {
			fail("migrations: %v", err)
		} else {
			fmt.Println("ok migrations applied")
			var v string
			if err := db.QueryRow("SELECT vec_version()").Scan(&v); err != nil {
				fail("sqlite-vec: %v", err)
			} else {
				fmt.Println("ok sqlite-vec", v)
			}
			db.Close()
		}
	}
	if memory.NewLocal(filepath.Join(data, "models", "multilingual-e5-small")).Installed() {
		fmt.Println("ok memory model")
	} else {
		fmt.Println("warn memory model not downloaded (118 MB, fetched by the first serve)")
	}
	installed := 0
	for _, d := range detectEngines(ctx) {
		if !d.installed {
			fmt.Printf("warn engine %s not installed (%s)\n", d.engine.Command, installHints[d.engine.Command])
			continue
		}
		installed++
		pctx, cancel := context.WithTimeout(ctx, 10*time.Second)
		_, err := acp.Probe(pctx, d.engine)
		cancel()
		if err != nil {
			fail("engine %s: %v", d.engine.Command, err)
		} else {
			fmt.Println("ok engine", d.engine.Command)
		}
	}
	if installed == 0 {
		fail("no engine installed")
	}
	if ln, err := net.Listen("tcp", net.JoinHostPort("127.0.0.1", strconv.Itoa(port))); err != nil {
		fail("port %d: %v", port, err)
	} else {
		ln.Close()
		fmt.Println("ok port", port, "free")
	}
	if len(failures) == 0 {
		return nil
	}
	return errors.New(strings.Join(failures, "\n"))
}

// resolveDataDir: explicit -data, else an existing ./.factory (dev), else ~/.legos when init has run there.
func resolveDataDir(explicit, fallback string) (string, error) {
	if explicit != "" {
		return filepath.Abs(explicit)
	}
	if info, err := os.Stat(".factory"); err == nil && info.IsDir() {
		return filepath.Abs(".factory")
	}
	if home, err := os.UserHomeDir(); err == nil {
		legos := filepath.Join(home, ".legos")
		if _, err := os.Stat(filepath.Join(legos, "config.toml")); err == nil || fallback == "" {
			return legos, nil
		}
	}
	return filepath.Abs(fallback)
}

func configPort(data string, port int, explicit bool) (int, error) {
	raw, err := os.ReadFile(filepath.Join(data, "config.toml"))
	if err != nil {
		return port, nil
	}
	for _, line := range strings.Split(string(raw), "\n") {
		line = strings.TrimSpace(line)
		if strings.HasPrefix(line, "[") {
			break
		}
		key, value, ok := strings.Cut(line, "=")
		value = strings.TrimSpace(value)
		switch strings.TrimSpace(key) {
		case "bind":
			if bind, _ := strconv.Unquote(value); ok && bind != "loopback" {
				return 0, fmt.Errorf("config.toml bind %q is not supported yet; use loopback", bind)
			}
		case "port":
			if n, err := strconv.Atoi(value); err == nil && ok && !explicit {
				port = n
			}
		}
	}
	return port, nil
}
