#!/usr/bin/env python3
"""F1 acceptance: goal propose → run → accept → PR opened, on the Rust daemon with the scripted fake ACP engine and a fake `gh`."""

import argparse
import json
import os
import re
import stat
import tempfile
import time
from pathlib import Path

from f0 import Studio, command

CHECKS = [{"kind": "command", "spec": {"run": "test -f hello.txt"}}, {"kind": "review", "spec": {"agent": "Iris"}}]


def plan(title, source, checks=CHECKS):
    return {"title": title, "type": "code", "checks": checks, "limits": {"minutes": 5, "tokens": 100000},
            "issues": [{"key": "impl", "agent": "Kai", "kind": "edit", "source": source, "title": title,
                        "brief": "Create hello.txt, then call issue_report.", "blocked_by": []}]}


def script(directory):
    propose = lambda title, source, checks=CHECKS: [{"mcp": "goal_propose", "args": plan(title, source, checks)}, {"text": "Proposed."}]
    marker = directory / "first-run"
    flaky = [{"kind": "command", "spec": {"run": f"[ -f {marker} ] || {{ touch {marker}; echo first run fails; exit 1; }}; test -f hello.txt"}}, CHECKS[1]]
    return {
        "Rhea": [propose("Add hello", "fixture")],
        "Remy": [propose("Add hello locally", "local", flaky)],
        "Rory": [propose("Discard me", "fixture")],
        "Kai": [[{"write": {"path": "hello.txt", "content": "hello\n"}},
                 {"mcp": "issue_report", "args": {"status": "done", "summary": "hello.txt added"}}]],
        "Iris": [[{"mcp": "issue_report", "args": {"status": "done", "summary": "Looks right", "verdict": "approve"}}]],
    }


def wait(studio, path, done, seconds=60):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        data = studio.call(path)[1]
        if done(data):
            return data
        time.sleep(0.2)
    raise AssertionError(f"timed out waiting on {path}: {json.dumps(data)[:1500]}")


def propose(studio, space, text, key):
    before = len(studio.call(f"/spaces/{space}/goals")[1]["items"])
    studio.call(f"/spaces/{space}/goals-chat/messages", "POST", {"text": text}, 202, key=key)
    goals = wait(studio, f"/spaces/{space}/goals", lambda data: len(data["items"]) > before)["items"]
    return goals[-1]


def git(studio, *args):
    return command(["git", *args], studio.env).strip()


def acceptance(studio, directory):
    studio.start()
    studio.token = studio.pair(re.search(r"Pairing code \(10 minutes\): ([A-Z0-9]{6})", studio.init)[1])["token"]
    spaces = [studio.call("/spaces", "POST", {"name": name}, 201)[1]["id"] for name in ("Remote", "Local", "Discard")]
    agents = {}
    for name, space in (("Rhea", spaces[0]), ("Remy", spaces[1]), ("Rory", spaces[2])):
        agents[name] = studio.call("/agents", "POST", {"name": name, "engine_id": "eng_codex", "can_lead": True,
                                                       "space_ids": [space]}, 201)[1]["id"]
    for name in ("Kai", "Iris"):
        agents[name] = studio.call("/agents", "POST", {"name": name, "engine_id": "eng_codex", "space_ids": spaces}, 201)[1]["id"]
    space = spaces[0]
    assert studio.call("/engines/eng_codex/test", "POST", {"agent_id": agents["Rhea"], "space_id": space})[1]["mcp_http"]

    remote, repo, local = directory / "remote.git", directory / "repo", directory / "local"
    git(studio, "init", "--bare", "-b", "main", str(remote))
    for path, origin in ((repo, remote), (local, None)):
        git(studio, "init", "-b", "main", str(path))
        (path / "README.md").write_text("fixture\n")
        git(studio, "-C", str(path), "add", ".")
        git(studio, "-C", str(path), "-c", "user.name=F1 test", "-c", "user.email=f1@example.invalid", "commit", "-m", "Baseline")
        if origin:
            git(studio, "-C", str(path), "remote", "add", "origin", str(origin))
            git(studio, "-C", str(path), "push", "origin", "main")
    for target in spaces:
        fixture = studio.call(f"/spaces/{target}/sources", "POST", {"kind": "repo", "name": "fixture", "path": str(repo)}, 201)[1]
        assert fixture["remote_url"] == str(remote)
        nowhere = studio.call(f"/spaces/{target}/sources", "POST", {"kind": "repo", "name": "local", "path": str(local)}, 201)[1]
        assert nowhere["remote_url"] is None
    gh_log = Path(studio.env["GH_LOG"])

    goal = propose(studio, space, "Propose the hello goal", "propose-1")
    assert goal["status"] == "proposed" and goal["type"] == "code" and [i["status"] for i in goal["issues"]] == ["todo"]
    assert [c["kind"] for c in goal["checks"]] == ["command", "review"]
    cards = [part for msg in studio.call(f"/spaces/{space}/goals-chat/messages")[1]["items"] for part in msg["parts"] if part["type"] == "card"]
    assert {"card": "goal_proposal", "type": "card", "ref": goal["id"]} in cards
    studio.call(f"/goals/{goal['id']}", "PATCH", {"title": "Add hello", "checks": goal["checks"], "issues": goal["issues"]},
                412)
    print("PASS lead proposes a goal in the goals chat; it waits as `proposed` with its issue and checks", flush=True)

    answer = studio.call(f"/spaces/{space}/goals-chat/messages", "POST", {"text": "go"}, 202, key="go-1")[1]
    assert answer["answered_card"] == goal["id"] and answer["routed_to"] == []
    reviewed = wait(studio, f"/goals/{goal['id']}", lambda data: data["status"] in ("review", "discarded") or data["phase"] == "blocked")
    assert reviewed["status"] == "review" and reviewed["phase"] is None, reviewed
    assert [i["status"] for i in reviewed["issues"]] == ["done", "done"] and reviewed["issues"][1]["kind"] == "review"
    assert all(c["state"] == "passed" and c["candidate_sha"] == reviewed["candidate"]["sha"] for c in reviewed["checks"])
    assert reviewed["delivery"] is None and not git(studio, "-C", str(remote), "branch", "--list", "goal/*")
    assert not gh_log.exists()
    branch = reviewed["candidate"]["branch"]
    assert git(studio, "-C", str(repo), "show", f"{branch}:hello.txt") == "hello"
    assert git(studio, "-C", str(repo), "branch", "--show-current") == "main"
    studio.call(f"/goals/{goal['id']}/publish", "POST", expected=409)
    print("PASS 'go' starts it; it waits in `review` with checks passed at the candidate sha and nothing pushed", flush=True)

    failed = studio.call(f"/goals/{goal['id']}/accept", "POST", expected=200, key="accept-0")[1]
    assert failed["status"] == "review" and failed["delivery"]["state"] == "failed" and "not logged in" in failed["delivery"]["error"], failed
    studio.call(f"/goals/{goal['id']}/accept", "POST", expected=409, key="accept-0b")
    accepted = studio.call(f"/goals/{goal['id']}/publish", "POST", expected=200, key="publish-1")[1]
    assert accepted["status"] == "done" and accepted["outcome"] == "pr_opened", accepted
    delivery = accepted["delivery"]
    assert delivery["state"] == "pr_open" and delivery["pr_number"] == 42 and delivery["branch"] == branch
    assert git(studio, "-C", str(remote), "rev-parse", f"refs/heads/{branch}") == reviewed["candidate"]["sha"]
    calls = gh_log.read_text().splitlines()
    assert any(call.startswith("pr create") and f"--head {branch}" in call for call in calls)
    assert not any("merge" in call for call in calls)
    studio.call(f"/goals/{goal['id']}/accept", "POST", expected=409, key="accept-2")
    studio.call(f"/goals/{goal['id']}/publish", "POST", expected=409, key="publish-2")
    texts = [part["text"] for msg in studio.call(f"/spaces/{space}/goals-chat/messages")[1]["items"] for part in msg["parts"] if part["type"] == "text"]
    assert any("Opened PR #42" in text for text in texts) and any(text.startswith("Started: Add hello") for text in texts)
    print("PASS a failed PR creation keeps the goal in `review`; publish retries, opens PR #42, ends `done`; nothing merges", flush=True)

    space = spaces[1]
    second = propose(studio, space, "Propose the local goal", "propose-2")
    studio.call(f"/goals/{second['id']}/start", "POST", expected=202)
    reviewed = wait(studio, f"/goals/{second['id']}", lambda data: data["status"] in ("review", "discarded") or data["phase"] == "blocked")
    assert reviewed["status"] == "review"
    assert reviewed["fix_rounds"] == 1 and [i["title"] for i in reviewed["issues"]][1].startswith("Fix: "), reviewed["issues"]
    assert all(c["state"] == "passed" and "fails" not in c["evidence"] for c in reviewed["checks"])
    before = len(gh_log.read_text().splitlines())
    finished = studio.call(f"/goals/{second['id']}/accept", "POST", expected=200, key="accept-3")[1]
    assert finished["status"] == "done" and finished["outcome"] == "branch_ready" and finished["delivery"]["state"] == "branch_ready", finished
    assert "pr_number" not in finished["delivery"] and len(gh_log.read_text().splitlines()) == before
    tree = studio.call(f"/spaces/{space}/tree")[1]
    assert any(w["id"] == finished["candidate"]["worktree_id"] for r in tree["repos"] for w in r["worktrees"])
    assert git(studio, "-C", str(local), "show", f"{finished['candidate']['branch']}:hello.txt") == "hello"
    print("PASS a failing check opens one auto-fix issue and passes on the next round; a repo with no remote ends `branch_ready`, no PR", flush=True)

    space = spaces[2]
    third = propose(studio, space, "Propose one to discard", "propose-3")
    declined = studio.call(f"/goals/{third['id']}/decline", "POST")[1]
    assert declined["status"] == "discarded" and declined["outcome"] == "declined"
    board = studio.call("/goals")[1]["items"]
    assert [g["status"] for g in board] == ["done", "done", "discarded"]
    assert [g["id"] for g in studio.call(f"/goals?space_id={space}")[1]["items"]] == [third["id"]]
    assert [g["id"] for g in studio.call("/goals?status=discarded")[1]["items"]] == [third["id"]]
    print("PASS decline discards a proposal and the Board list filters by status", flush=True)

    studio.stop()
    studio.start()
    assert studio.call(f"/goals/{goal['id']}")[1]["delivery"]["pr_number"] == 42
    print("PASS goals and delivery survive a restart", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--factory", type=Path, required=True)
    parser.add_argument("--fakeengine", type=Path, required=True)
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="legos-f1-") as folder:
        directory = Path(folder)
        home = directory / "home"
        home.mkdir(mode=0o700)
        bin_dir = directory / "bin"
        bin_dir.mkdir()
        (bin_dir / "codex-acp").symlink_to(options.fakeengine.resolve())
        gh = bin_dir / "gh"
        gh.write_text('#!/bin/sh\necho "$@" >> "$GH_LOG"\n'
                      'case "$1 $2" in\n"pr view") exit 1;;\n"pr create") if [ ! -f "$GH_LOG.failed" ]; then touch "$GH_LOG.failed"; echo "gh: not logged in" >&2; exit 1; fi; echo "https://github.com/acme/fixture/pull/42";;\n*) exit 2;;\nesac\n')
        gh.chmod(gh.stat().st_mode | stat.S_IXUSR)
        turns = directory / "turns.json"
        turns.write_text(json.dumps(script(directory)))
        env = {**os.environ, "HOME": str(home), "PATH": f"{bin_dir}:/usr/bin:/bin", "LEGOS_FAKE_SCRIPT": str(turns),
               "GH_LOG": str(directory / "gh.log")}
        studio = Studio(str(options.factory.resolve()), directory, env)
        try:
            acceptance(studio, directory)
        finally:
            studio.stop()


if __name__ == "__main__":
    main()
