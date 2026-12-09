#!/usr/bin/env python3
"""F10 gate: real-engine smoke (Claude + Codex) on the Rust daemon, checking per-turn token accounting.

Spends real tokens. Needs --yes-spend-tokens. --dry-run only checks imports, arguments and engine detection.
"""

import argparse
import asyncio
import json
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
import uuid
from pathlib import Path

from websockets.asyncio.client import connect

ENGINES = {"claude": "claude-agent-acp", "codex": "codex-acp", "antigravity": "agy"}
PROMPT = "Reply with exactly: pong"
BANNER = """\
================================================================
 F10 REAL-ENGINE SMOKE: this sends real prompts to real engines
 and SPENDS REAL TOKENS on your Claude / Codex accounts.
================================================================"""


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


class Daemon:
    def __init__(self, binary, data):
        self.port = free_port()
        self.binary, self.data = binary, data
        out = subprocess.run([binary, "init", "--data", str(data), "--port", str(self.port)],
                             capture_output=True, text=True, check=True, timeout=30).stdout
        self.code = re.search(r"Pairing code[^:]*: ([A-Z0-9]{6})", out)[1]
        self.log = (data / "daemon.log").open("ab")
        self.proc = subprocess.Popen([binary, "serve", "--data", str(data), "--port", str(self.port)],
                                     stdout=self.log, stderr=self.log)
        self.token = None
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            assert self.proc.poll() is None, "daemon exited; see " + str(data / "daemon.log")
            try:
                self.call("/health")
                break
            except urllib.error.URLError:
                time.sleep(0.1)
        else:
            raise AssertionError("daemon health never became ready")
        self.token = self.call("/pair", "POST", {"code": self.code, "device_name": "f10-smoke", "platform": "macos"})["token"]

    def call(self, path, method="GET", payload=None, timeout=120):
        headers = {"Accept": "application/json"}
        if self.token:
            headers["Authorization"] = "Bearer " + self.token
        if payload is not None:
            headers["Content-Type"] = "application/json"
        if method == "POST":
            headers["Idempotency-Key"] = str(uuid.uuid4())
        req = urllib.request.Request(f"http://127.0.0.1:{self.port}/api/v1{path}",
                                     json.dumps(payload).encode() if payload is not None else None, headers, method=method)
        try:
            with urllib.request.urlopen(req, timeout=timeout) as res:
                raw = res.read()
        except urllib.error.HTTPError as err:
            raise AssertionError(f"{method} {path} -> {err.code}: {err.read().decode()[:500]}")
        return json.loads(raw) if raw else None

    def stop(self):
        if self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.proc.kill()


def texts(parts):
    return "".join(p.get("text", "") for p in parts if isinstance(p, dict))


async def one_turn(d, agent_id):
    """Sends PROMPT on the agent chat; returns (reply, turn_ms) once the streamed reply completes."""
    ticket = d.call("/stream-tickets", "POST", {"target": "stream"})["ticket"]
    async with connect(f"ws://127.0.0.1:{d.port}/api/v1/stream?ticket={ticket}", open_timeout=5, max_size=8 * 1024 * 1024) as ws:
        await ws.send(json.dumps({"op": "hello"}))
        await asyncio.wait_for(ws.recv(), 5)
        await ws.send(json.dumps({"op": "subscribe", "topics": [f"agent:{agent_id}"]}))
        await ws.send(json.dumps({"op": "resume", "after": 0}))
        start = time.monotonic()
        sent = d.call(f"/agents/{agent_id}/chat/messages", "POST", {"text": PROMPT})
        user_msg = sent["message"]["id"]
        async with asyncio.timeout(180):
            async for frame in ws:
                ev = json.loads(frame)
                if ev.get("type") == "message.completed" and ev["data"].get("id") != user_msg \
                        and ev["data"].get("author", {}).get("kind", "agent") == "agent":
                    turn_ms = (time.monotonic() - start) * 1000
                    return texts(ev["data"].get("parts", [])), turn_ms
    raise AssertionError("stream closed before the reply completed")


def smoke_engine(d, key):
    engine_id = "eng_" + key
    engine = d.call(f"/engines/{engine_id}")
    if not engine.get("installed") or engine.get("status") in ("missing", "unsupported"):
        return {"engine": key, "skipped": f"not usable on daemon (status={engine.get('status')})"}
    d.call(f"/engines/{engine_id}/test", "POST", {})  # spawn+initialize only, no tokens
    space = d.call("/spaces", "POST", {"name": f"F10 smoke {key}"})["id"]
    agent = d.call(f"/engines/{engine_id}/agent", "POST", {"space_id": space})["id"]
    reply, turn_ms = asyncio.run(one_turn(d, agent))
    if not reply.strip():  # completed event may carry no parts; fall back to history
        msgs = d.call(f"/agents/{agent}/chat/messages?latest=true&limit=5")["items"]
        reply = next((texts(m["parts"]) for m in reversed(msgs) if m["author"]["kind"] == "agent"), "")
    assert reply.strip(), f"{key}: empty reply"
    deadline = time.monotonic() + 15
    while True:  # run row is finalised after the stream completes
        run = next(iter(d.call(f"/runs?agent_id={agent}")["items"]), None)
        if run and run["state"] not in ("queued", "starting", "running", "awaiting_permission", "cancelling"):
            break
        assert time.monotonic() < deadline, f"{key}: run never reached a terminal state: {run}"
        time.sleep(0.5)
    usage = run.get("usage") or {}
    tin, tout = usage.get("input_tokens"), usage.get("output_tokens")
    return {
        "engine": key, "reply": reply.strip()[:80], "run_state": run["state"], "ttft_ms": run.get("ttft_ms"),
        "turn_ms": round(turn_ms), "tokens_in": tin, "tokens_out": tout, "tokens_total": usage.get("total_tokens"),
        "cost": run.get("cost"), "tokens_recorded": tin is not None and tout is not None,
    }


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--studio", type=Path, default=Path(__file__).resolve().parent.parent / "daemon/target/debug/studio")
    ap.add_argument("--engine", choices=ENGINES, action="append", help="Only this engine (repeatable)")
    ap.add_argument("--dry-run", action="store_true", help="Check args, imports and engine detection; send nothing")
    ap.add_argument("--yes-spend-tokens", action="store_true", help="Required to send real prompts")
    opts = ap.parse_args()

    wanted = opts.engine or ["claude", "codex"]
    found = {k: shutil.which(ENGINES[k]) for k in wanted}
    for k, path in found.items():
        print(f"{k}: {ENGINES[k]} -> {path or 'NOT INSTALLED (will skip)'}")
    if opts.dry_run:
        print(f"dry-run ok: studio={'present' if opts.studio.exists() else 'MISSING'} at {opts.studio}")
        return 0
    print(BANNER)
    if not opts.yes_spend_tokens:
        print("Refusing to run: pass --yes-spend-tokens to confirm.", file=sys.stderr)
        return 2
    assert opts.studio.exists(), f"build the daemon first: {opts.studio}"
    ready = [k for k, p in found.items() if p]
    if not ready:
        print("No engines installed; nothing to test.", file=sys.stderr)
        return 1

    results = []
    with tempfile.TemporaryDirectory(prefix="legos-f10-") as folder:
        d = Daemon(str(opts.studio.resolve()), Path(folder))  # real HOME kept so engines use the owner's logins
        try:
            for k in ready:
                try:
                    results.append(smoke_engine(d, k))
                except Exception as err:
                    results.append({"engine": k, "error": str(err)})
        finally:
            d.stop()
    for r in results:
        print(json.dumps(r))
    ran = [r for r in results if "skipped" not in r]
    ok = bool(ran) and all(r.get("tokens_recorded") for r in ran)
    print("F10 smoke:", "PASS" if ok else "FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
