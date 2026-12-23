#!/usr/bin/env python3
"""Budget admission, restart, and Home totals using scripted ACP turns."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
import re
import sqlite3
import tempfile
import time
from pathlib import Path

from f0 import Studio, command
from live_goal import plan, propose


def eventually(read, ready):
    for _ in range(150):
        value = read()
        if ready(value):
            return value
        time.sleep(0.1)
    raise AssertionError(value)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--studio", required=True, type=Path)
    parser.add_argument("--fakeengine", required=True, type=Path)
    args = parser.parse_args()

    with tempfile.TemporaryDirectory(prefix="legos-f6-") as temp:
        root = Path(temp)
        home = root / "home"
        home.mkdir()
        script = root / "script.json"
        usage = {"inputTokens": 6, "outputTokens": 4, "totalTokens": 10}
        script.write_text(json.dumps({"Kai": [[{"text": "Run recorded"}, {"usage": usage},
                                                {"cost": 0.1}, {"cost": 0.2}]],
                                      "Iris": [[{"text": "Token-only run"}, {"usage": usage}]],
                                      "Rhea": [[{"mcp":"goal_propose","args":plan("Add hello", "fixture", builder="Remy")}, {"cost": 0.75}]],
                                      "Remy": [[{"write":{"path":"hello.txt","content":"hello\n"}},
                                                {"mcp":"issue_report","args":{"status":"done","summary":"File added"}}]]}))
        (root / "codex-acp").symlink_to(args.fakeengine.resolve())
        (root / "claude-agent-acp").symlink_to(args.fakeengine.resolve())
        node = Studio(str(args.studio.resolve()), root, {
            **os.environ, "HOME": str(home), "PATH": f"{root}:/usr/bin:/bin",
            "LEGOS_FAKE_SCRIPT": str(script), "TZ": "Asia/Jakarta",
        })
        try:
            node.start()
            node.token = node.pair(re.search(r"Pairing code \(10 minutes\): (\w+)", node.init)[1])["token"]
            call = node.call
            space = call("/spaces", "POST", {"name": "Payments", "budget_monthly_usd": 10}, 201)[1]["id"]
            kai = call("/agents", "POST", {"name": "Kai", "engine_id": "eng_codex", "budget_monthly_usd": 0.3, "space_ids": [space]}, 201)[1]["id"]
            iris = call("/agents", "POST", {"name": "Iris", "engine_id": "eng_claude"}, 201)[1]["id"]
            key = 0

            def send(agent, expected):
                nonlocal key
                key += 1
                return call(f"/agents/{agent}/chat/messages", "POST", {"text": "Work"},
                            expected, key=f"f6-{key}")[1]

            def patch(path, body):
                _, _, headers = call(path)
                return call(path, "PATCH", body, headers={"If-Match": headers["ETag"]})[1]

            def runs(agent=None):
                query = f"?agent_id={agent}" if agent else ""
                return call(f"/runs{query}")[1]["items"]

            def cards():
                return [c for c in call("/questions")[1]["items"] if c.get("kind") == "budget"]

            sent = send(kai, 202)
            eventually(lambda: runs(kai), lambda rows: len(rows) == 1 and rows[0]["usage"] is not None)
            first = send(kai, 402)
            assert (first["code"], first["scope"], first["scope_id"], first["unit"]) == ("budget_exhausted", "agent", kai, "usd"), first
            assert abs(first["spent"] - 0.3) < 1e-9 and first["limit"] == 0.3 and first["resets_at"]
            replay = call(f"/agents/{kai}/chat/messages", "POST", {"text": "Work"}, 202, key="f6-1")[1]
            assert replay["message"]["id"] == sent["message"]["id"]
            with ThreadPoolExecutor(max_workers=4) as pool:
                refusals = list(pool.map(lambda i: call(f"/agents/{kai}/chat/messages", "POST", {"text":"Work"}, 402,
                                                      key=f"f6-concurrent-{i}")[1], range(4)))
            assert all(result["scope_id"] == kai for result in refusals)
            assert len(cards()) == len(runs(kai)) == 1
            card = cards()[0]["id"]
            print("PASS USD hard stop returns 402, concurrent refusals share one card, and idempotent replay starts no turn")

            node.stop()
            node.start()
            assert cards()[0]["id"] == card
            send(kai, 402)
            assert len(cards()) == 1
            limit = patch(f"/agents/{kai}", {"budget_monthly_usd": 0.6})
            assert limit["budget_monthly_usd"] == 0.6 and not cards()
            send(kai, 202)
            eventually(lambda: runs(kai), lambda rows: len(rows) == 2 and all(r["usage"] is not None for r in rows))
            assert cards()[0]["id"] == card
            print("PASS restart preserves the card, raising the cap resumes, and same-month exhaustion reuses it")

            settings = "/workspace/settings"
            patch(settings, {"token_budget": 10})
            send(iris, 202)
            eventually(lambda: runs(iris), lambda rows: len(rows) == 1 and rows[0]["usage"] is not None)
            blocked = send(iris, 402)
            assert (blocked["scope"], blocked["unit"], blocked["spent"]) == ("workspace", "tokens", 10), blocked
            assert len(cards()) == 2
            summary = call("/metrics/summary?range=7d")[1]
            all_runs = runs()
            assert summary["runs"] == len(all_runs) == 3
            assert summary["tokens"] == sum(r["usage"]["total_tokens"] for r in all_runs) == 30
            assert abs(summary["cost"] - sum(r["cost"] or 0 for r in all_runs)) < 1e-9
            month = call(settings)[1]["spend"]["month"]
            assert month["unpriced_tokens"] == 10
            assert month["starts_at"].endswith("T17:00:00.000Z") and month["resets_at"].endswith("T17:00:00.000Z"), month
            print("PASS unpriced turns count towards the token cap, and Home totals reconcile to run rows")

            with sqlite3.connect(home / ".legos" / "legos-rs.db") as db:
                db.execute("UPDATE entities SET data=json_set(data,'$.created_at','2000-01-01T00:00:00.000Z','$.started_at','2000-01-01T00:00:00.000Z') WHERE kind='run'")
                db.execute("UPDATE entities SET data=json_set(data,'$.resets_at','2000-02-01T00:00:00.000Z') WHERE kind='budget'")
            node.stop()
            node.start()
            eventually(cards, lambda rows: not rows)
            assert call(settings)[1]["spend"]["month"]["cost"] is None
            assert call(settings)[1]["spend"]["month"]["tokens"] == 0
            send(kai, 202)
            print("PASS expired cards clear and prior-month spend cannot block a new turn")

            queued_issues(node, root, patch, cards)

        finally:
            node.stop()


def queued_issues(node, root, patch, cards):
    call = node.call
    repo = root / "repo"
    command(["git", "init", "-b", "main", str(repo)], node.env)
    command(["git", "-C", str(repo), "-c", "user.name=Fixture", "-c", "user.email=fixture@example.test",
             "commit", "--allow-empty", "-m", "Baseline"], node.env)
    space = call("/spaces", "POST", {"name": "Budgeted goal", "budget_monthly_usd": 0.75}, 201)[1]["id"]
    for name, role, cap in [("Rhea", "Planner", None), ("Remy", "Builder", None), ("Iris", "Reviewer", 0)]:
        if name == "Iris":
            reviewer = next(a["id"] for a in call("/agents")[1]["items"] if a["name"] == "Iris")
            patch(f"/agents/{reviewer}", {"space_ids": [space], "budget_monthly_usd": cap})
        else:
            call("/agents", "POST", {"name":name,"role":role,"space_ids":[space],"engine_id":"eng_codex"}, 201)
    call("/engines/eng_codex/test", "POST", {})
    call("/engines/eng_claude/test", "POST", {})
    patch("/workspace/settings", {"token_budget": None})
    call(f"/spaces/{space}/sources", "POST", {"name":"fixture","kind":"repo","path":str(repo)}, 201)

    script_path = Path(node.env["LEGOS_FAKE_SCRIPT"])
    script = json.loads(script_path.read_text())
    script["Iris"] = [[{"mcp":"issue_report","args":{"status":"done","summary":"Ready","verdict":"approve"}}]]
    script_path.write_text(json.dumps(script))
    goal = propose(node, space, "Propose the goal", "f6-goal", {})
    target = f"/goals/{goal['id']}"
    eventually(cards, lambda rows: any(row["scope_id"] == space for row in rows))
    call(f"{target}/start", "POST", expected=202)
    db_path = Path(node.env["HOME"]) / ".legos" / "legos-rs.db"

    def wait_ids():
        with sqlite3.connect(db_path) as db:
            return [row[0] for row in db.execute("SELECT parent FROM entities WHERE kind='budget_wait'")]

    eventually(wait_ids, lambda ids: ids == [goal["id"]])
    current = call(target)[1]
    assert current["status"] == "running" and current["issues"][0]["status"] == "todo", current
    assert current["issues"][0]["attempt"] == 0
    node.stop()
    node.start()
    assert wait_ids() == [goal["id"]] and call(target)[1]["phase"] != "blocked"

    patch(f"/spaces/{space}", {"budget_monthly_usd": 1})
    current = eventually(lambda: call(target)[1], lambda view: len(view["issues"]) == 2 and wait_ids() == [goal["id"]])
    assert [i["status"] for i in current["issues"]] == ["done", "todo"], current
    review_id = current["issues"][1]["id"]
    patch(f"/agents/{reviewer}", {"budget_monthly_usd": 1})
    reviewed = eventually(lambda: call(target)[1], lambda view: view["status"] == "review")
    assert len(reviewed["issues"]) == 2 and not wait_ids(), reviewed
    assert all(i["attempt"] == 1 for i in reviewed["issues"]), reviewed
    assert len(call(f"/runs?issue_id={review_id}")[1]["items"]) == 1
    check_id = reviewed["checks"][1]["id"]
    call(f"/checks/{check_id}/rerun", "POST", expected=202)
    rerun = eventually(lambda: call(target)[1], lambda view: view["status"] == "review" and len(view["issues"]) == 3)
    assert rerun["checks"][1]["candidate_sha"] == reviewed["checks"][1]["candidate_sha"], rerun
    call(f"{target}/accept", "POST", key="f6-complete")
    assert call(f"/metrics/summary?space_id={space}")[1]["goals_done"] == 1
    assert any(row["action"] == "goal.branch_ready" for row in call(f"/activity?space_id={space}")[1]["items"])
    jobs = call(f"/metrics/throughput?space_id={space}")[1]
    changes = call(f"/activity?space_id={space}&action=issue.state_changed&to=done")[1]["items"]
    assert sum(bucket["issues_done"] for bucket in jobs["items"]) == len(changes) == 3
    print("PASS a space-stopped issue survives restart and a waiting review resumes once after raising the agent cap")
    print("PASS a manual rerun at the same candidate starts a fresh review and Home drill-down matches completed jobs")


if __name__ == "__main__":
    main()
