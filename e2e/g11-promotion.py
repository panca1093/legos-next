#!/usr/bin/env python3
"""Verify memory promotion survives a daemon restart on an isolated fake-engine node."""

import argparse
import json
import os
import re
import sqlite3
import sys
import tempfile
import time
from pathlib import Path

from f0 import Studio


def exercise(studio, fixture, log):
    studio.start()
    code = re.search(r"Pairing code \(10 minutes\): ([A-Z0-9]{6})", studio.init)[1]
    studio.token = studio.pair(code)["token"]
    studio.call("/engines/eng_codex/test", "POST", {})

    def create(path, payload):
        return studio.call(path, "POST", payload, 201)[1]

    agents = [
        create("/agents", {"name": name, "role": "builder", "engine_id": "eng_codex", "can_lead": True})
        for name in ("Learner", "Peer")
    ]
    learner, peer = (agent["id"] for agent in agents)
    origin, destination = (
        create("/spaces", {"name": name, "agent_ids": [learner, peer], "lead_agent_id": learner})["id"]
        for name in ("Origin", "Destination")
    )

    def notes(scope, identifier, review=False):
        path = f"/memory?scope={scope}&scope_id={identifier}"
        if review:
            path += "&review=pending"
        return studio.call(path)[1]["items"]

    def prompts():
        if not log.exists():
            return []
        return [
            "".join(part.get("text", "") for part in json.loads(line)["prompt"])
            for line in log.read_text().splitlines()
        ]

    def turn(agent, key, space=None):
        if space:
            session = create(
                f"/spaces/{space}/sessions",
                {"title": key, "lead_agent_id": agent, "mode": "none"},
            )
            chat, path = session["id"], f"/sessions/{session['id']}/messages"
        else:
            chat, path = None, f"/agents/{agent}/chat/messages"
        before = len(prompts())
        studio.call(path, "POST", {"text": "Check reusable lessons."}, 202, key=key)
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            replies = [row for row in studio.call(path)[1]["items"] if row["author"]["kind"] == "agent"]
            if replies and replies[-1]["state"] in ("completed", "failed"):
                reply = replies[-1]
                assert reply["state"] == "completed", reply
                captured = prompts()
                assert len(captured) == before + 1
                return chat, reply, captured[-1]
            time.sleep(0.05)
        raise AssertionError(f"Timed out waiting for {key}")

    title, unapproved = "Check base ancestry", "Unapproved merge convention"
    fixture.write_text(json.dumps({"Learner": [[
        {"mcp": "memory_save", "args": {"title": title, "body": "Check ancestry before opening a follow-up PR."}},
        {"mcp": "memory_save", "args": {"scope": "space", "title": unapproved, "body": "Always squash merges."}},
        {"text": "Reviewed branch overlap."},
    ]]}))
    source_chat, source_turn, _ = turn(learner, "learn", origin)
    [private] = notes("agent", learner)
    [proposal] = notes("space", origin, review=True)
    assert proposal["title"] == unapproved
    source = private["source"]
    assert source["chat_id"] == source_chat and source["turn_id"] == source_turn["id"]
    assert source["agent_id"] == learner and private["saved_by"] == f"agent:{learner}"
    original_receipt = source_turn["memory"]

    note_path = f"/memory/{private['id']}"
    etag = studio.call(note_path)[2]["ETag"]
    _, _, headers = studio.call(note_path, "PATCH", {"pinned": True}, headers={"If-Match": etag})
    for _ in range(2):
        moved = studio.call(
            note_path + "/promote", "POST", {"space_id": destination},
            headers={"If-Match": headers["ETag"]},
        )[1]
        assert moved["id"] == private["id"] and moved.get("source") is None

    studio.stop()
    fixture.write_text(json.dumps({name: [[{"text": "Recall checked."}]] for name in ("Learner", "Peer")}))
    studio.start()
    assert notes("agent", learner) == [] and notes("space", origin) == []
    [shared] = notes("space", destination)
    assert shared["id"] == private["id"] and shared["title"] == title
    assert shared["saved_by"] == shared["promoted_from"] == f"agent:{learner}"
    assert shared.get("source") is None
    assert notes("space", origin, review=True)[0]["id"] == proposal["id"]
    history = studio.call(f"/sessions/{source_chat}/messages")[1]["items"]
    assert next(row["memory"] for row in history if row["id"] == source_turn["id"]) == original_receipt

    db = Path(agents[0]["identity_folder"]).parent.parent / "legos-rs.db"
    with sqlite3.connect(f"{db.as_uri()}?mode=ro", uri=True) as connection:
        (stored_source,) = connection.execute(
            "SELECT json_extract(data,'$.source') FROM entities WHERE id=?",
            (private["id"],),
        ).fetchone()
    assert json.loads(stored_source) == source
    print("PASS promotion is idempotent and retains the author, source and original task receipt after daemon restart")

    for agent, name in ((learner, "learner"), (peer, "peer")):
        for space, scope, included in ((destination, "destination", True), (origin, "origin", False)):
            _, reply, prompt = turn(agent, f"{name}-{scope}", space)
            assert (f"- {title}:" in prompt) == included
            assert unapproved not in prompt
            assert (private["id"] in [row["note_id"] for row in reply["memory"]["included"]]) == included
    _, reply, prompt = turn(learner, "learner-private")
    assert title not in prompt and unapproved not in prompt and not reply["memory"]["included"]
    print("PASS both agents recall the moved lesson only in the destination and no prompt includes the unapproved proposal")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--studio", type=Path, required=True)
    parser.add_argument("--fakeengine", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="legos-g11-promotion-") as tmp:
        directory = Path(tmp)
        home, binaries = directory / "home", directory / "bin"
        home.mkdir()
        binaries.mkdir()
        (binaries / "codex-acp").symlink_to(args.fakeengine.resolve())
        fixture, log = directory / "engine.json", directory / "prompts"
        fixture.write_text("{}")
        env = {
            **os.environ, "HOME": str(home), "PATH": f"{binaries}:/usr/bin:/bin",
            "LEGOS_FAKE_SCRIPT": str(fixture), "LEGOS_FAKE_PROMPT_LOG": str(log),
        }
        studio = Studio(str(args.studio.resolve()), directory, env)
        try:
            exercise(studio, fixture, log)
        except BaseException:
            print(studio.log.read_text()[-3000:], file=sys.stderr)
            raise
        finally:
            studio.stop()


if __name__ == "__main__":
    main()
