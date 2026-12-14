#!/usr/bin/env python3
"""F1 acceptance: goal propose → run → accept → PR opened, on the Rust daemon with the scripted fake ACP engine and a fake `gh`."""

import argparse
import concurrent.futures
import urllib.error
import urllib.request
import json
import os
import re
import sqlite3
import subprocess
import stat
import tempfile
import time
from pathlib import Path

from f0 import Studio, command

CHECKS = [{"kind": "command", "spec": {"run": "test -f hello.txt"}}, {"kind": "review", "spec": {"agent": "Iris"}}]


def plan(title, source, checks=CHECKS, builder="Kai"):
    return {"title": title, "type": "code", "checks": checks, "limits": {"minutes": 5, "tokens": 100000},
            "issues": [{"key": "impl", "agent": builder, "kind": "edit", "source": source, "title": title,
                        "brief": "Create hello.txt, then call issue_report.", "blocked_by": []}]}


def script(directory):
    propose = lambda title, source, checks=CHECKS, builder="Kai": [{"mcp": "goal_propose", "args": plan(title, source, checks, builder)}, {"text": "Proposed."}]
    marker = directory / "first-run"
    flaky = [{"kind": "command", "spec": {"run": f"[ -f {marker} ] || {{ touch {marker}; echo first run fails; exit 1; }}; test -f hello.txt"}}, CHECKS[1]]
    return {
        "Rhea": [propose("Add hello", "fixture")],
        "Remy": [propose("Add hello locally", "local", flaky)],
        "Rory": [propose("Discard me", "fixture")],
        "Rita": [propose("Cancel me mid-run", "fixture", builder="Sam")],
        "Ross": [propose("Survive a restart", "fixture", builder="Sam")],
        "Rex": [propose("Race the delivery", "fixture")],
        "Rue": [propose("Hang up mid-delivery", "fixture")],
        "Rob": [propose("Break after the claim", "fixture")],
        "Sam": [[{"sleep_ms": 5000}, {"write": {"path": "hello.txt", "content": "hello\n"}},
                 {"mcp": "issue_report", "args": {"status": "done", "summary": "hello.txt added"}}]],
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


def ensure_session(studio, space, sessions_by_space):
    if space not in sessions_by_space:
        sessions_by_space[space] = studio.call(f"/spaces/{space}/sessions", "POST", {"mode": "none", "title": "Goal session"}, 201)[1]["id"]
    return sessions_by_space[space]


def propose(studio, space, text, key, sessions_by_space):
    before = len(studio.call(f"/spaces/{space}/goals")[1]["items"])
    sid = ensure_session(studio, space, sessions_by_space)
    studio.call(f"/sessions/{sid}/messages", "POST", {"text": text}, 202, key=key)
    goals = wait(studio, f"/spaces/{space}/goals", lambda data: len(data["items"]) > before)["items"]
    return goals[-1]


def status(studio, path, method="POST", payload=None):
    request = urllib.request.Request(f"http://127.0.0.1:{studio.port}/api/v1{path}", json.dumps(payload).encode() if payload else None,
                                     {"Authorization": f"Bearer {studio.token}", "Content-Type": "application/json"}, method=method)
    try:
        with urllib.request.urlopen(request, timeout=20) as response:
            return response.status
    except urllib.error.HTTPError as error:
        return error.code


def git(studio, *args):
    return command(["git", *args], studio.env).strip()


def acceptance(studio, directory):
    studio.start()
    studio.token = studio.pair(re.search(r"Pairing code \(10 minutes\): ([A-Z0-9]{6})", studio.init)[1])["token"]
    names = ("Remote", "Local", "Discard", "Cancel", "Restart", "Race", "Hangup", "Broken")
    spaces = [studio.call("/spaces", "POST", {"name": name}, 201)[1]["id"] for name in names]
    agents = {}
    for name, space in zip(("Rhea", "Remy", "Rory", "Rita", "Ross", "Rex", "Rue", "Rob"), spaces):
        agents[name] = studio.call("/agents", "POST", {"name": name, "engine_id": "eng_codex", "can_lead": True,
                                                       "space_ids": [space]}, 201)[1]["id"]
    for name in ("Kai", "Iris", "Sam"):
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
    sessions_by_space = {}

    goal = propose(studio, space, "Propose the hello goal", "propose-1", sessions_by_space)
    sid = sessions_by_space[space]
    assert goal["status"] == "proposed" and goal["type"] == "code" and [i["status"] for i in goal["issues"]] == ["todo"]
    assert [c["kind"] for c in goal["checks"]] == ["command", "review"]
    cards = [part for msg in studio.call(f"/sessions/{sid}/messages")[1]["items"] for part in msg["parts"] if part["type"] == "card"]
    assert {"card": "goal_proposal", "type": "card", "ref": goal["id"]} in cards
    studio.call(f"/goals/{goal['id']}", "PATCH", {"title": "Add hello", "checks": goal["checks"], "issues": goal["issues"]},
                412)
    print("PASS lead proposes a goal in the session; it waits as `proposed` with its issue and checks", flush=True)

    answer = studio.call(f"/sessions/{sid}/messages", "POST", {"text": "go"}, 202, key="go-1")[1]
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
    texts = [part["text"] for msg in studio.call(f"/sessions/{sid}/messages")[1]["items"] for part in msg["parts"] if part["type"] == "text"]
    assert any("Opened PR #42" in text for text in texts) and any(text.startswith("Started: Add hello") for text in texts)
    print("PASS a failed PR creation keeps the goal in `review`; publish retries, opens PR #42, ends `done`; nothing merges", flush=True)

    space = spaces[1]
    second = propose(studio, space, "Propose the local goal", "propose-2", sessions_by_space)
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
    third = propose(studio, space, "Propose one to discard", "propose-3", sessions_by_space)
    declined = studio.call(f"/goals/{third['id']}/decline", "POST")[1]
    assert declined["status"] == "discarded" and declined["outcome"] == "declined"
    board = studio.call("/goals")[1]["items"]
    assert [g["status"] for g in board if g["space_id"] in spaces[:3]] == ["done", "done", "discarded"]
    assert [g["id"] for g in studio.call(f"/goals?space_id={space}")[1]["items"]] == [third["id"]]
    assert [g["id"] for g in studio.call("/goals?status=discarded")[1]["items"]] == [third["id"]]
    print("PASS decline discards a proposal and the Board list filters by status", flush=True)

    running = lambda data: data["issues"][0]["status"] == "in_progress"
    started = lambda index, text, key: (propose(studio, spaces[index], text, key, sessions_by_space), None)[0]

    cancelled = started(3, "Propose the cancel goal", "propose-4")
    studio.call(f"/goals/{cancelled['id']}/start", "POST", expected=202)
    wait(studio, f"/goals/{cancelled['id']}", running)
    stopped = studio.call(f"/goals/{cancelled['id']}/cancel", "POST", expected=202)[1]
    assert stopped["status"] == "discarded" and stopped["outcome"] == "cancelled"
    after = wait(studio, f"/goals/{cancelled['id']}", lambda data: data["issues"][0]["status"] == "cancelled")
    assert after["status"] == "discarded" and not git(studio, "-C", str(remote), "branch", "--list", "goal/*cancel*")
    print("PASS cancel during a run stops the turn, cancels the issue and keeps the goal discarded", flush=True)

    survivor = started(4, "Propose the restart goal", "propose-5")
    studio.call(f"/goals/{survivor['id']}/start", "POST", expected=202)
    wait(studio, f"/goals/{survivor['id']}", running)
    studio.stop()
    studio.start()
    hurt = studio.call(f"/goals/{survivor['id']}")[1]
    assert hurt["status"] == "running" and hurt["phase"] == "blocked" and "restart" in hurt["reason"], hurt
    assert hurt["issues"][0]["status"] == "blocked"
    studio.call(f"/issues/{hurt['issues'][0]['id']}/retry", "POST", {}, 202)
    wait(studio, f"/goals/{survivor['id']}", lambda data: data["status"] == "review")
    print("PASS a restart mid-run blocks the goal as interrupted; retrying the issue brings it to review", flush=True)

    racing = started(5, "Propose the race goal", "propose-6")
    studio.call(f"/goals/{racing['id']}/start", "POST", expected=202)
    wait(studio, f"/goals/{racing['id']}", lambda data: data["status"] == "review")
    subprocess.run(["chmod", "-R", "a-w", str(remote)], check=True)
    refused = studio.call(f"/goals/{racing['id']}/accept", "POST", expected=200, key="race-accept")[1]
    subprocess.run(["chmod", "-R", "u+w", str(remote)], check=True)
    assert refused["status"] == "review" and refused["delivery"]["state"] == "failed" and "git push failed" in refused["delivery"]["error"], refused
    assert studio.call(f"/goals/{racing['id']}/accept", "POST", expected=200, key="race-accept")[1] == refused
    Path(str(gh_log) + ".slow").touch()
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        first = pool.submit(status, studio, f"/goals/{racing['id']}/publish")
        second = pool.submit(status, studio, f"/goals/{racing['id']}/publish")
        time.sleep(0.8)
        guarded = sorted([status(studio, f"/goals/{racing['id']}/cancel"), status(studio, f"/goals/{racing['id']}/reopen", payload={"text": "again"}),
                          status(studio, f"/checks/{refused['checks'][0]['id']}/rerun")])
        codes = sorted([first.result(), second.result()])
    assert guarded == [409, 409, 409] and codes == [200, 409], (guarded, codes)
    final = studio.call(f"/goals/{racing['id']}")[1]
    assert final["status"] == "done" and final["delivery"]["state"] == "pr_open"
    assert status(studio, f"/checks/{final['checks'][0]['id']}/rerun") == 409
    assert studio.call(f"/spaces/{spaces[5]}/goals?status=done")[1]["items"][0]["id"] == racing["id"]
    print("PASS a rejected push stays in review and replays on the same key; two publishes yield one PR; cancel, reopen and rerun get 409 while delivery is pending", flush=True)

    hung = started(6, "Propose the hangup goal", "propose-7")
    studio.call(f"/goals/{hung['id']}/start", "POST", expected=202)
    wait(studio, f"/goals/{hung['id']}", lambda data: data["status"] == "review")
    try:
        urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{studio.port}/api/v1/goals/{hung['id']}/accept", b"",
                               {"Authorization": f"Bearer {studio.token}"}, method="POST"), timeout=0.5)
    except OSError:
        pass
    finished = wait(studio, f"/goals/{hung['id']}", lambda data: data["delivery"] and data["delivery"]["state"] != "pending", 30)
    assert finished["status"] == "done" and finished["delivery"]["state"] == "pr_open", finished
    print("PASS a client that hangs up mid-delivery does not strand it: the PR still opens and the goal ends done", flush=True)

    broken = started(7, "Propose the broken goal", "propose-8")
    studio.call(f"/goals/{broken['id']}/start", "POST", expected=202)
    reviewed = wait(studio, f"/goals/{broken['id']}", lambda data: data["status"] == "review")
    database = sqlite3.connect(studio.directory / "home" / ".legos" / "legos-rs.db", timeout=10)
    database.execute("DELETE FROM entities WHERE kind = 'worktree' AND id = ?", (reviewed["candidate"]["worktree_id"],))
    database.commit()
    database.close()
    failed = studio.call(f"/goals/{broken['id']}/accept", "POST", expected=200)[1]
    assert failed["status"] == "review" and failed["delivery"]["state"] == "failed", failed
    assert studio.call(f"/goals/{broken['id']}/cancel", "POST", expected=202)[1]["status"] == "discarded"
    print("PASS an error after the delivery claim marks it failed, never pending; the goal stays actionable", flush=True)

    studio.stop()
    studio.start()
    assert studio.call(f"/goals/{goal['id']}")[1]["delivery"]["pr_number"] == 42
    print("PASS goals and delivery survive a restart", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--studio", type=Path, required=True)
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
                      'case "$1 $2" in\n"pr view") exit 1;;\n"pr create") [ ! -f "$GH_LOG.slow" ] || sleep 2; if [ ! -f "$GH_LOG.failed" ]; then touch "$GH_LOG.failed"; echo "gh: not logged in" >&2; exit 1; fi; echo "https://github.com/acme/fixture/pull/42";;\n*) exit 2;;\nesac\n')
        gh.chmod(gh.stat().st_mode | stat.S_IXUSR)
        turns = directory / "turns.json"
        turns.write_text(json.dumps(script(directory)))
        env = {**os.environ, "HOME": str(home), "PATH": f"{bin_dir}:/usr/bin:/bin", "LEGOS_FAKE_SCRIPT": str(turns),
               "GH_LOG": str(directory / "gh.log")}
        studio = Studio(str(options.studio.resolve()), directory, env)
        try:
            acceptance(studio, directory)
        finally:
            studio.stop()


if __name__ == "__main__":
    main()
