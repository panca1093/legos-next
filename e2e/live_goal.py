"""M2.2 smoke: one goal (propose, go, edit, check, review) reaches `met` on real engines in a throwaway repo."""

import argparse
import json
import os
import subprocess
import tempfile
import time
import urllib.request
import uuid
from collections import deque
from pathlib import Path
from threading import Thread

PLAN = {
    "title": "Add Sub",
    "limits": {"minutes": 15, "tokens": 3000000},
    "checks": [{"kind": "command", "spec": {"run": "go test ./..."}}, {"kind": "review", "spec": {"agent": "Iris"}}],
    "issues": [{"key": "impl", "agent": "Kai", "kind": "edit", "source": "fixture", "title": "Add Sub",
                "brief": "Add func Sub(a, b int) int returning a-b to calc.go and a TestSub in calc_test.go. Run go test ./... then call issue_report with status done.",
                "blocked_by": []}],
}
ASK = ("Call the goal_propose tool exactly once with exactly this JSON as its arguments, then reply with one short sentence: "
       + json.dumps(PLAN))


def main(binary, lead, builder, reviewer, timeout, model_dir):
    with tempfile.TemporaryDirectory(prefix="legos-m22-") as path:
        root = Path(path)
        repo = root / "repo"
        repo.mkdir()

        def git(*args):
            subprocess.run(["git", "-c", "user.name=Legos fixture", "-c", "user.email=fixture@example.invalid",
                            "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", *args],
                           cwd=repo, check=True, capture_output=True)
        git("init", "-b", "main")
        (repo / "go.mod").write_text("module fixture\n\ngo 1.21\n")
        (repo / "calc.go").write_text("package fixture\n\nfunc Add(a, b int) int { return a + b }\n")
        (repo / "calc_test.go").write_text('package fixture\n\nimport "testing"\n\nfunc TestAdd(t *testing.T) {\n\tif Add(1, 2) != 3 {\n\t\tt.Fatal("add")\n\t}\n}\n')
        git("add", ".")
        git("commit", "-m", "Fixture")
        node = root / "node"
        if model_dir:
            (node / "models").mkdir(parents=True)
            (node / "models" / "multilingual-e5-small").symlink_to(model_dir)
        p = subprocess.Popen([binary, "serve", "-data", str(node), "-port", "0"], cwd=root, stdout=subprocess.DEVNULL,
                             stderr=subprocess.PIPE, text=True)
        try:
            prefix = "Legos listening at "
            line = p.stderr.readline().strip()
            assert line.startswith(prefix), "daemon failed to start: " + line
            origin = line.removeprefix(prefix)
            code = p.stderr.readline().strip().split(": ", 1)[1]
            Thread(target=deque, args=(p.stderr, 0), daemon=True).start()
            token = None

            def req(method, path, data=None, key=None):
                headers = {"Content-Type": "application/json"}
                if token:
                    headers["Authorization"] = "Bearer " + token
                if key:
                    headers["Idempotency-Key"] = key
                body = json.dumps(data).encode() if data is not None else None
                r = urllib.request.Request(origin + "/api/v1" + path, body, headers, method=method)
                with urllib.request.urlopen(r, timeout=30) as response:
                    value = response.read()
                    return json.loads(value) if value else None

            token = req("POST", "/pair", {"code": code, "device_name": "smoke", "platform": "cli"})["token"]
            space = req("POST", "/spaces", {"name": "M2.2 smoke"})["id"]
            req("POST", f"/spaces/{space}/sources", {"kind": "repo", "name": "fixture", "path": str(repo.resolve())})
            for name, engine, can_lead in (("Rhea", lead, True), ("Kai", builder, False), ("Iris", reviewer, False)):
                caps = req("POST", f"/engines/eng_{engine}/test")
                agent = req("POST", "/agents", {"name": name, "role": "dev", "engine_id": "eng_" + engine, "can_lead": can_lead})
                print(f"{name} on {engine}: ACP {caps['protocol_version']} ready={agent.get('ready')}", flush=True)
                if can_lead:
                    lead_id = agent["id"]
            session = req("POST", f"/spaces/{space}/sessions", {"mode": "none", "lead_agent_id": lead_id})["id"]
            req("POST", f"/sessions/{session}/messages", {"text": ASK}, str(uuid.uuid4()))
            deadline, started, answered, state, goal_id = time.time() + timeout, False, set(), None, None
            while time.time() < deadline:
                time.sleep(3)
                for item in req("GET", "/permissions")["items"]:
                    if item["id"] not in answered:
                        allow = next((o for o in item.get("options", []) if o.get("kind") == "allow_once"), None)
                        if allow:
                            req("POST", f"/permissions/{item['id']}/answer", {"option_id": allow["optionId"]})
                            answered.add(item["id"])
                            print("allowed once:", item.get("title") or item.get("tool"), flush=True)
                goals = req("GET", f"/spaces/{space}/goals")["items"]
                if not goals:
                    continue
                goal_id, now = goals[0]["id"], goals[0]["state"]
                if now != state:
                    state = now
                    print("goal state:", state, flush=True)
                if state == "proposed" and not started:
                    started = True
                    req("POST", f"/sessions/{session}/messages", {"text": "go"}, str(uuid.uuid4()))
                if state in ("met", "blocked", "failed", "cancelled"):
                    break
            goal = req("GET", f"/goals/{goal_id}") if goal_id else {}
            print(json.dumps({"state": state, "candidate": goal.get("candidate"), "checks": [(c["kind"], c["state"]) for c in goal.get("checks", [])]}), flush=True)
            if state != "met":
                print("goal:", json.dumps({k: goal.get(k) for k in ("state", "blocked_reason", "reason", "usage", "limits", "issues")})[:1500], flush=True)
            runs = req("GET", f"/runs?space_id={space}")["items"] if goal_id else []
            for run in runs:
                print("run", run.get("agent_id"), run.get("engine"), "stop", run.get("stop_reason"), "usage", run.get("usage"), "cost", run.get("cost"), flush=True)
            return state == "met" and bool(runs) and all(r.get("usage") for r in runs)
        finally:
            p.terminate()
            try:
                p.wait(timeout=10)
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--lead", default="claude")
    parser.add_argument("--builder", default="codex")
    parser.add_argument("--reviewer", default="claude")
    parser.add_argument("--timeout", type=int, default=900)
    parser.add_argument("--model-dir", type=Path, help="existing multilingual-e5-small files, symlinked to skip the download")
    o = parser.parse_args()
    ok = main(str(o.binary.resolve()), o.lead, o.builder, o.reviewer, o.timeout, o.model_dir and o.model_dir.resolve())
    print("PASS" if ok else "FAIL")
    raise SystemExit(not ok)
