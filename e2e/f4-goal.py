#!/usr/bin/env python3
"""F4 + F1: a note saved inside a goal waits for the owner after the goal ends `done`, and goes away when it is discarded.

Usage: python3 e2e/f4-goal.py --studio server/target/debug/studio --fakeengine server/target/fakeengine
"""

import argparse
import json
import os
import re
import tempfile
from pathlib import Path

from f0 import Studio
from live_goal import CHECKS, git, plan, propose, wait


def builder(title):
    return [[{"mcp": "memory_save", "args": {"title": title, "body": "Deploys go through the blue pipeline", "scope": "space"}},
             {"write": {"path": "hello.txt", "content": "hello\n"}},
             {"mcp": "issue_report", "args": {"status": "done", "summary": "hello.txt added"}}]]


def acceptance(studio, directory):
    studio.start()
    studio.token = studio.pair(re.search(r"Pairing code \(10 minutes\): ([A-Z0-9]{6})", studio.init)[1])["token"]
    spaces = [studio.call("/spaces", "POST", {"name": name}, 201)[1]["id"] for name in ("Kept", "Dropped")]
    for name, space in zip(("Rhea", "Rory"), spaces):
        studio.call("/agents", "POST", {"name": name, "engine_id": "eng_codex", "can_lead": True, "space_ids": [space]}, 201)
    for name in ("Kai", "Iris"):
        studio.call("/agents", "POST", {"name": name, "engine_id": "eng_codex", "space_ids": spaces}, 201)
    local = directory / "local"
    git(studio, "init", "-b", "main", str(local))
    (local / "README.md").write_text("fixture\n")
    git(studio, "-C", str(local), "add", ".")
    git(studio, "-C", str(local), "-c", "user.name=F4 test", "-c", "user.email=f4@example.invalid", "commit", "-m", "Baseline")
    for space in spaces:
        studio.call(f"/spaces/{space}/sources", "POST", {"kind": "repo", "name": "local", "path": str(local)}, 201)

    def notes(space):
        return studio.call(f"/memory?scope=space&scope_id={space}")[1]["items"]

    def proposals(space):
        return studio.call(f"/memory?scope=space&scope_id={space}&review=pending")[1]["items"]

    kept = propose(studio, spaces[0], "Propose the kept goal", "propose-1", {})
    studio.call(f"/goals/{kept['id']}/start", "POST", expected=202)
    review = wait(studio, f"/goals/{kept['id']}", lambda g: g["status"] in ("review", "discarded"))
    assert review["status"] == "review", review
    assert notes(spaces[0]) == []
    (note,) = proposals(spaces[0])
    assert note["state"] == "pending" and note["goal_id"] == kept["id"] and note["saved_by"].startswith("agent:"), note
    done = studio.call(f"/goals/{kept['id']}/accept", "POST", expected=200, key="accept-1")[1]
    assert done["status"] == "done", done
    assert notes(spaces[0]) == [], "finishing the goal does not replace the owner's approval"
    studio.call(f"/memory/{note['id']}/review", "POST", {"decision": "approve"}, 200)
    (approved,) = notes(spaces[0])
    assert approved["id"] == note["id"] and approved["state"] == "saved", approved
    print("PASS a note from a goal waits for the owner after the goal is done and is saved on approval", flush=True)

    dropped = propose(studio, spaces[1], "Propose the dropped goal", "propose-2", {})
    studio.call(f"/goals/{dropped['id']}/start", "POST", expected=202)
    review = wait(studio, f"/goals/{dropped['id']}", lambda g: g["status"] in ("review", "discarded"))
    assert review["status"] == "review" and [n["state"] for n in proposals(spaces[1])] == ["pending"]
    assert studio.call(f"/goals/{dropped['id']}/cancel", "POST", expected=202)[1]["status"] == "discarded"
    assert notes(spaces[1]) == [] and proposals(spaces[1]) == []
    print("PASS a discarded goal deletes its pending notes", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--studio", type=Path, required=True)
    parser.add_argument("--fakeengine", type=Path, required=True)
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="legos-f4-goal-") as folder:
        directory = Path(folder)
        home = directory / "home"
        home.mkdir(mode=0o700)
        bin_dir = directory / "bin"
        bin_dir.mkdir()
        (bin_dir / "codex-acp").symlink_to(options.fakeengine.resolve())
        turns = directory / "turns.json"
        turns.write_text(json.dumps({
            "Rhea": [[{"mcp": "goal_propose", "args": plan("Kept goal", "local")}, {"text": "Proposed."}]],
            "Rory": [[{"mcp": "goal_propose", "args": plan("Dropped goal", "local")}, {"text": "Proposed."}]],
            "Kai": builder("Pipeline"),
            "Iris": [[{"mcp": "issue_report", "args": {"status": "done", "summary": "Looks right", "verdict": "approve"}}]],
        }))
        env = {**os.environ, "HOME": str(home), "PATH": f"{bin_dir}:/usr/bin:/bin", "LEGOS_FAKE_SCRIPT": str(turns)}
        studio = Studio(str(options.studio.resolve()), directory, env)
        try:
            acceptance(studio, directory)
        finally:
            studio.stop()


if __name__ == "__main__":
    main()
