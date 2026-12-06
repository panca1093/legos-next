package acp

import (
	"os"
	"path/filepath"
	"testing"
)

func TestLoadHostEngines(t *testing.T) {
	path := filepath.Join(t.TempDir(), "engines.json")
	write := func(definition string) {
		t.Helper()
		if err := os.WriteFile(path, []byte(definition), 0600); err != nil {
			t.Fatal(err)
		}
	}
	load := func(definition string) Engine {
		t.Helper()
		write(definition)
		engines, err := LoadEngines(path)
		if err != nil || len(engines) != len(Presets)+1 {
			t.Fatalf("load registry: %+v, %v", engines, err)
		}
		return engines[len(Presets)]
	}
	first := load(`[{"key":"fixture","name":"Fixture","command":"/path/to/adapter","args":["acp"]}]`)
	revised := load(`[{"key":"fixture","name":"Fixture","command":"/path/to/adapter","args":["acp","--profile=another"]}]`)
	if first.ID() != "eng_fixture" || first.ReadOnly || first.Revision == "" || first.ProbeKey() == revised.ProbeKey() {
		t.Fatalf("unexpected engine configuration: %+v, %+v", first, revised)
	}
	for _, definition := range []string{
		`[{"key":"fixture","name":"Fixture","command":"./adapter"}]`,
		`[{"key":"claude","name":"Override","command":"/path/to/adapter"}]`,
		`[{"key":"fixture","name":"Fixture","command":"/path/to/adapter","read_only":true}]`,
		`[{"key":"fixture","name":"Fixture","command":"/path/to/adapter","env":{"SECRET":{"ref":"API_KEY"}}}]`,
	} {
		write(definition)
		if _, err := LoadEngines(path); err == nil {
			t.Fatal("accepted an unsupported custom engine definition")
		}
	}
}
