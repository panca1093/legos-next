#!/usr/bin/env python3
"""Drive G11 identity, proposals and warm ACP turns on an isolated FakeEngine node."""

import argparse
import hashlib
import json
import os
import re
import sqlite3
import stat
import sys
import tempfile
import time
from pathlib import Path

from f0 import Studio, text_of


def wait_for(read, check):
    end = time.monotonic() + 10
    while time.monotonic() < end:
        value = read()
        if check(value):
            return value
        time.sleep(0.05)
    raise AssertionError("Timed out: " + repr(value))


def atomic_write(path, text):
    scratch = path.with_suffix(".tmp")
    scratch.write_text(text)
    scratch.replace(path)


def exercise(studio, fixture):
    studio.start()
    code = re.search(r"Pairing code \(10 minutes\): ([A-Z0-9]{6})", studio.init)[1]
    studio.token = studio.pair(code)["token"]
    engine = {"engine_id": "eng_codex", "memory_on": False}
    agent = studio.call("/agents", "POST", {**engine, "name": "Rhea", "role": "builder"}, 201)[1]
    custom = studio.call("/agents", "POST", {**engine, "name": "Custom", "role": "custom"}, 201)[1]
    assert agent["soul"].startswith("Implement") and custom["soul"].startswith("Work as a teammate")
    base = "/agents/" + agent["id"]
    folder = Path(agent["identity_folder"])
    soul = folder / "SOUL.md"
    rules = folder / "AGENTS.md"
    manifest = folder / "agent.json"
    assert (folder / "skills").is_dir()
    assert stat.S_IMODE(folder.stat().st_mode) == 0o700
    assert all(stat.S_IMODE(path.stat().st_mode) == 0o600 for path in (soul, rules, manifest))
    assert json.loads(manifest.read_text())["hashes"]["SOUL.md"] == agent["soul_hash"]
    soul_path, rules_path = base + "/files/SOUL.md", base + "/files/AGENTS.md"
    studio.call(base + "/files/agent.json", expected=404)
    studio.call(base + "/files/%2E%2E", expected=404)
    studio.call(soul_path, "PUT", {"text": "draft"}, expected=428)

    updated_rules = "Verify evidence before reporting."
    rules_hash = hashlib.sha256(updated_rules.encode()).hexdigest()
    script = [[{"sleep_ms": 450}, {"text": "First."}], [{"text": "Second."}], [{"text": "Third."}]]
    script.append([
        {"mcp": "instructions_propose", "args": {"base_hash": rules_hash, "text": f"Rule {index}.", "reason": f"Rationale {index}."}}
        for index in range(3)
    ])
    fixture.write_text(json.dumps({"Rhea": script}))
    log = studio.directory / "prompts"

    def prompts():
        return [json.loads(line)["prompt"][0]["text"] for line in log.read_text().splitlines()] if log.exists() else []

    messages = base + "/chat/messages"

    def begin(text):
        return studio.call(messages, "POST", {"text": text}, 202, key=text)

    def finish(count):
        replies = lambda: [row for row in studio.call(messages)[1]["items"] if row["author"]["kind"] == "agent"]
        return wait_for(replies, lambda rows: len(rows) >= count and all(row["state"] in ("completed", "failed") for row in rows))

    begin("one")
    wait_for(prompts, lambda rows: len(rows) == 1)
    studio.call(base + "/archive", "POST", expected=409)
    original_rules = rules.read_text()
    for draft in ("draft one", "draft two", "Final soul"):
        atomic_write(soul, draft)
    atomic_write(rules, updated_rules)
    assert studio.call(base)[1]["soul"] == agent["soul"]
    assert all(row["state"] == "completed" for row in finish(1))
    assert f"> {agent['soul']}" in prompts()[0] and f"> {original_rules}" in prompts()[0]
    begin("two")
    assert all(row["state"] == "completed" for row in finish(2))
    assert "> Final soul" in prompts()[1] and f"> {updated_rules}" in prompts()[1]
    assert "draft one" not in prompts()[1]
    assert studio.call(base)[1]["soul"] == "Final soul"
    atomic_write(soul, "reverted")
    atomic_write(soul, "Final soul")
    begin("three")
    assert all(row["state"] == "completed" for row in finish(3))
    assert "SOUL.md" not in prompts()[2] and "AGENTS.md" not in prompts()[2]
    notices = [text_of(row) for row in studio.call(messages)[1]["items"] if row["author"]["kind"] == "system"]
    assert notices == ["Updated SOUL.md and AGENTS.md applied."], notices
    for line in (studio.directory / "session-new").read_text().splitlines():
        params = json.loads(line)
        assert str(folder) not in json.dumps(params)
    print("PASS defaults, permissions, coalesced edits, active snapshot, one notice and warm delta")

    begin("four")
    assert all(row["state"] == "completed" for row in finish(4))
    proposals_path = base + "/instruction-proposals"
    proposals = studio.call(proposals_path)[1]
    assert len(proposals) == 3 and rules.read_text() == updated_rules
    reject, approve, stale = [proposals_path + "/" + proposal["id"] for proposal in proposals]
    assert studio.call(reject + "/reject", "POST")[1]["state"] == "rejected"
    assert rules.read_text() == updated_rules
    approved = studio.call(approve + "/approve", "POST")[1]
    assert studio.call(approve + "/approve", "POST")[1] == approved
    stale_result = studio.call(stale + "/approve", "POST", expected=409)[1]
    assert stale_result["code"] == "changed_on_disk" and stale_result["current"]["text"] == approved["text"]
    assert rules.read_text() == approved["text"] and soul.read_text() == "Final soul"
    print("PASS real MCP proposal, reject, approve, replay and stale review")

    _, before, headers = studio.call(soul_path)
    atomic_write(soul, "Saved outside Studio")
    changed = studio.call(
        soul_path, "PUT", {"text":"Stale draft"}, expected=409, headers={"If-Match": headers["ETag"]}
    )[1]
    assert changed["current"]["text"] == "Saved outside Studio"
    assert studio.call(base)[1]["soul_hash"] == before["hash"]
    updated = studio.call(
        base, "PATCH", {"soul": "Saved in Studio"}, headers={"If-Match": changed["current"]["hash"]}
    )[1]
    assert soul.read_text() == updated["soul"] == "Saved in Studio"
    assert json.loads(manifest.read_text())["hashes"]["SOUL.md"] == updated["soul_hash"]

    outside = studio.directory / "outside"
    outside.write_text("Do not read me")
    soul.unlink()
    soul.symlink_to(outside)
    studio.call(soul_path, expected=503)
    begin("unreadable")
    assert any(row["state"] == "failed" for row in finish(5))
    assert len(prompts()) == 4 and outside.read_text() == "Do not read me"
    soul.unlink()
    soul.write_text("Migrated disk soul")
    print("PASS stale edit, conditional PATCH, manifest, rejected symlink and stopped dispatch")

    studio.stop()
    db = folder.parent.parent / "legos-rs.db"
    with sqlite3.connect(db) as conn:
        conn.execute(
            "UPDATE entities SET data=json_remove(data,'$.soul_hash','$.instructions_hash') WHERE id=?",
            (agent["id"],),
        )
    studio.start()
    assert studio.call(base)[1]["soul"] == "Migrated disk soul"
    manifest_before = manifest.stat().st_mtime_ns
    studio.stop()
    assert "Existing SOUL.md superseded cached identity" in studio.log.read_text()
    studio.start()
    assert manifest.stat().st_mtime_ns == manifest_before
    custom_base = "/agents/" + custom["id"]
    implicit = studio.call("/engines/eng_codex/agent", "POST", {})[1]
    studio.call(f"/agents/{implicit['id']}/archive", "POST", expected=409)
    guarded_space = studio.call("/spaces", "POST", {"name": "Led space", "agent_ids": [agent["id"]]}, 201)[1]
    studio.call(f"/spaces/{guarded_space['id']}/sessions", "POST", {"mode": "none", "title": "Led session"}, 201)
    studio.call(base + "/archive", "POST", expected=409)
    private = studio.call("/memory", "POST", {"scope":"agent", "scope_id":custom["id"], "title":"Private", "body":"Check ancestry."}, 201)[1]
    shared = studio.call("/memory", "POST", {"scope":"space", "scope_id":guarded_space["id"], "title":"Shared", "body":"Keep evidence."}, 201)[1]
    studio.call(custom_base + "?confirm=true", "DELETE", expected=404)
    studio.call(custom_base + "/chat")
    custom_file = custom_base + "/files/SOUL.md"
    old_soul = studio.call(custom_file)[1]
    assert studio.call(custom_base + "/archive", "POST")[1]["archived"]
    studio.stop()
    studio.start()
    assert custom["id"] not in [row["id"] for row in studio.call("/agents")[1]["items"]]
    assert custom["id"] in [row["id"] for row in studio.call("/agents?archived=true")[1]["items"]]
    studio.call(custom_base + "/chat/messages")
    studio.call(custom_base + "/chat/messages", "POST", {"text":"blocked"}, expected=404, key="archived")
    assert studio.call(custom_file)[1] == old_soul
    studio.call(custom_file, "PUT", {"text":"blocked"}, expected=404, headers={"If-Match":old_soul["hash"]})
    assert studio.call(f"/memory/{private['id']}")[1]["body"] == private["body"]
    studio.call(custom_base, "DELETE", expected=409)
    assert not studio.call(custom_base + "/restore", "POST")[1]["archived"]
    assert studio.call(custom_file)[1] == old_soul
    assert studio.call(f"/memory/{private['id']}")[1]["body"] == private["body"]
    studio.call(custom_base + "/archive", "POST")
    studio.call(custom_base + "?confirm=true", "DELETE", expected=204)
    assert not Path(custom["identity_folder"]).exists()
    studio.call(f"/memory/{private['id']}", expected=404)
    assert studio.call(f"/memory/{shared['id']}")[1]["body"] == shared["body"]
    print("PASS guarded archive, persisted archive across restart, readable files and history, restore, confirmed purge and shared note preservation")

    root = folder.parent
    original_agents = studio.call("/agents")[1]["items"]
    root.rename(root.with_suffix(".backup"))
    root.write_text("cannot make an agent folder")
    studio.call("/agents", "POST", {**engine, "name": "Failed create"}, 503)
    assert studio.call("/agents")[1]["items"] == original_agents
    print("PASS existing disk soul wins, startup migration is idempotent and failed folder creation adds no agent")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--studio", type=Path, required=True)
    parser.add_argument("--fakeengine", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="legos-g11-identity-") as tmp:
        directory = Path(tmp)
        home, binaries = directory / "home", directory / "bin"
        home.mkdir()
        binaries.mkdir()
        (binaries / "codex-acp").symlink_to(args.fakeengine.resolve())
        fixture = directory / "engine.json"
        fixture.write_text("{}")
        env = {**os.environ, "HOME": str(home), "PATH": f"{binaries}:/usr/bin:/bin",
               "LEGOS_FAKE_SCRIPT": str(fixture), "LEGOS_FAKE_PROMPT_LOG": str(directory / "prompts"),
               "LEGOS_FAKE_NEW_LOG": str(directory / "session-new")}
        studio = Studio(str(args.studio.resolve()), directory, env)
        try:
            exercise(studio, fixture)
        except BaseException:
            print(studio.log.read_text()[-3000:], file=sys.stderr)
            raise
        finally:
            studio.stop()


if __name__ == "__main__":
    main()
