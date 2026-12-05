"""Verify real M1 harness streaming and rejected approval in disposable worktrees."""

import argparse
import asyncio
import os
import json
from collections import deque
from pathlib import Path
import subprocess
import tempfile
import urllib.request
import uuid
from threading import Thread

from websockets.asyncio.client import connect

ENGINES = ("claude", "codex", "antigravity")

async def main(binary, engines):
    successful = True
    with tempfile.TemporaryDirectory(prefix="legos-m1-live-") as path:
        root = Path(path)
        repo = root / "repo"
        repo.mkdir()
        def git(*args):
            subprocess.run(["git", "-c", "user.name=Legos fixture", "-c",
                            "user.email=fixture@example.invalid", "-c",
                            "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null",
                            *args], cwd=repo, check=True, capture_output=True)
        git("init", "-b", "main")
        (repo / "probe.txt").write_text("Legos M1 fixture\n")
        (repo / ".claude").mkdir()
        (repo / ".claude" / "settings.json").write_text(json.dumps({"permissions":{"ask":["Bash","Write","Edit"]}}))
        git("add", "probe.txt", ".claude/settings.json")
        git("commit", "-m", "Fixture")
        p = subprocess.Popen([binary,"serve","-data",str(root/"node"),"-port","0"],
                             cwd=root, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, env={**os.environ,"INITIAL_AGENT_MODE":"read-only"})
        try:
            prefix = "Legos listening at "
            line = p.stderr.readline().strip()
            assert line.startswith(prefix), "daemon failed to start"
            origin = line.removeprefix(prefix)
            pairing_line = p.stderr.readline().strip()
            code = pairing_line.split(": ",1)[1]
            Thread(target=deque, args=(p.stderr, 0), daemon=True).start()
            token = None
            def req(method, path, data=None, key=None):
                headers = {"Content-Type":"application/json"}
                if token:
                    headers["Authorization"] = "Bearer "+token
                if key:
                    headers["Idempotency-Key"] = key
                payload = json.dumps(data).encode() if data is not None else None
                request = urllib.request.Request(origin+"/api/v1"+path, payload, headers,method=method)
                with urllib.request.urlopen(request,timeout=10) as response:
                    value=response.read()
                    return json.loads(value) if value else None
            token=req("POST","/pair",{"code":code,"device_name":"smoke","platform":"cli"})["token"]
            space=req("POST","/spaces",{"name":"Temporary M1 fixture"})["id"]
            source=req("POST",f"/spaces/{space}/sources",{"kind":"repo","name":"fixture","path":str(repo.resolve())})["id"]
            for engine in engines:
                caps=req("POST",f"/engines/eng_{engine}/test")
                agent=req("POST","/agents",{"name":engine,"role":"tester","engine_id":"eng_"+engine})["id"]
                created = req("POST",f"/spaces/{space}/sessions",{"mode":"branch","source_id":source,"lead_agent_id":agent})
                session = created["id"]
                worktree = Path(req("GET", f"/worktrees/{created['worktree_id']}")["path"])
                chunks=0
                decision=False
                resolved=False
                done=False
                try:
                    async with asyncio.timeout(60):
                        async with connect(origin.replace("http://","ws://",1)+"/api/v1/stream",
                                           additional_headers={"Authorization":"Bearer "+token},
                                           max_size=8*1024*1024) as ws:
                            await ws.send(json.dumps({"op":"subscribe","topics":["session:"+session]}))
                            await ws.send(json.dumps({"op":"resume","after":0}))
                            req("POST",f"/sessions/{session}/messages",{
                                "text":"First reply with the text Ready. Then use your terminal tool for exactly this harmless checkout-local command: touch ./m1-smoke.txt. Ask for approval before the command. If declined, stop and reply Declined. Do not run any other command."
                            }, str(uuid.uuid4()))
                            async for frame in ws:
                                event=json.loads(frame)
                                kind=event.get("type")
                                data=event.get("data",{})
                                if kind=="permission.requested" and not decision:
                                    reject=next((option for option in data["options"]
                                                 if option["kind"] == "reject_once"),None)
                                    if reject:
                                        req("POST",f"/permissions/{data['id']}/answer",{"option_id":reject["optionId"]})
                                        decision=True
                                elif kind=="permission.resolved":
                                    resolved=True
                                elif kind=="message.delta":
                                    chunks+=1
                                elif kind=="session.typing" and data.get("on") is False:
                                    done=True
                                    break
                except TimeoutError:
                    req("POST",f"/sessions/{session}/stop")
                passed = bool(chunks and decision and resolved and done and not (worktree / "m1-smoke.txt").exists())
                successful = successful and passed
                print(f"{engine}: passed={passed} ACP={caps['protocol_version']} text_chunks={chunks} approval_answered={decision} approval_resolved={resolved} turn_finished={done}",flush=True)
        finally:
            p.terminate()
            try: p.wait(timeout=10)
            except subprocess.TimeoutExpired: p.kill(); p.wait()

    return successful

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="Path to the built factory daemon")
    parser.add_argument("--engine", choices=ENGINES, action="append", help="Run only the named harness")
    options = parser.parse_args()
    raise SystemExit(not asyncio.run(main(str(options.binary.resolve()), options.engine or ENGINES)))
