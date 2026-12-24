#!/usr/bin/env python3
"""F0 acceptance against a fresh daemon using the existing Go scripted fake ACP engine."""

import argparse
import asyncio
import json
import os
import re
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

from websockets.asyncio.client import connect
from websockets.exceptions import InvalidStatus


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def command(args, env):
    return subprocess.run(args, env=env, capture_output=True, text=True, check=True, timeout=30).stdout


class Studio:
    def __init__(self, binary, directory, env):
        self.binary = binary
        self.directory = directory
        self.env = env
        self.port = free_port()
        self.token = None
        self.log = directory / "daemon.log"
        self.proc = None
        self.init = command([binary, "init", "--port", str(self.port)], env)

    def start(self):
        with self.log.open("ab") as output:
            self.proc = subprocess.Popen([self.binary, "serve"], env=self.env, stdout=output, stderr=output)
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            if self.proc.poll() is not None:
                raise AssertionError(self.log.read_text())
            try:
                _, data, _ = self.call("/health")
                assert data["status"] == "ok"
                return
            except urllib.error.URLError:
                time.sleep(0.05)
        raise AssertionError("health did not become ready")

    def stop(self):
        if self.proc and self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait(timeout=5)

    def call(self, path, method="GET", payload=None, expected=200, key=None, auth=True, headers=None):
        headers = {"Accept": "application/json", **(headers or {})}
        if auth and self.token:
            headers["Authorization"] = f"Bearer {self.token}"
        if key:
            headers["Idempotency-Key"] = key
        if payload is not None:
            headers["Content-Type"] = "application/json"
        req = urllib.request.Request(
            f"http://127.0.0.1:{self.port}/api/v1{path}",
            data=json.dumps(payload).encode() if payload is not None else None,
            headers=headers,
            method=method,
        )
        try:
            res = urllib.request.urlopen(req, timeout=7)
        except urllib.error.HTTPError as err:
            res = err
        with res:
            raw = res.read()
            data = json.loads(raw) if raw else None
            assert res.code == expected, (path, res.code, data)
            if res.code >= 400:
                assert res.headers.get_content_type() == "application/problem+json", (path, res.headers)
            return res.code, data, res.headers

    def ticket(self):
        return self.call("/stream-tickets", "POST", {"target": "stream"}, 201)[1]["ticket"]

    def websocket(self, ticket):
        return connect(f"ws://127.0.0.1:{self.port}/api/v1/stream?ticket={ticket}", open_timeout=5)

    async def subscribe(self, ticket, topics, seq):
        ws = await self.websocket(ticket)
        await ws.send(json.dumps({"op": "hello"}))
        welcome = json.loads(await asyncio.wait_for(ws.recv(), 5))
        assert welcome["op"] == "welcome" and welcome["oldest_seq"] <= welcome["seq"] + 1
        await ws.send(json.dumps({"op": "subscribe", "topics": topics}))
        await ws.send(json.dumps({"op": "resume", "after": seq}))
        return ws

    def pair(self, code, name="Studio E2E", status=201):
        return self.call("/pair", "POST", {"code": code, "device_name": name, "platform": "macos"}, status)[1]


async def events_until(ws, key):
    events = []
    async with asyncio.timeout(10):
        while True:
            frame = json.loads(await ws.recv())
            assert frame["op"] == "event", frame
            events.append(frame)
            if key(frame):
                return events


def text_of(msg):
    return "".join(part["text"] for part in msg["parts"] if part["type"] == "text")


async def reject_ticket(studio, ticket):
    try:
        ws = await studio.websocket(ticket)
    except InvalidStatus as error:
        assert error.response.status_code == 401, error
        assert json.loads(error.response.body)["code"] == "invalid_ticket"
    else:
        await ws.close()
        raise AssertionError("Invalid ticket was accepted")


async def acceptance(studio):
    doctor = command([studio.binary, "doctor"], studio.env)
    assert "ok migrations and sqlite-vec" in doctor and "ok Codex initializes ACP v1" in doctor
    studio.start()
    print("PASS fresh HOME init → doctor → serve reports healthy", flush=True)

    code = re.search(r"Pairing code \(10 minutes\): ([A-Z0-9]{6})", studio.init)[1]
    paired = studio.pair(code)
    studio.token = paired["token"]
    assert paired["device"]["permissions"] == ["terminal"]
    studio.pair(code, status=400)
    studio.call("/node", expected=401, auth=False)
    studio.call("/node")
    fresh_code = studio.call("/pairing-codes", "POST", expected=201)[1]["code"]
    paired_second = studio.pair(fresh_code, "Second device")
    assert paired_second["device"]["permissions"] == []
    expired = studio.ticket()
    ticket_start = time.monotonic()

    space = studio.call("/spaces", "POST", {"name": "Smoke"}, 201)[1]
    agent = studio.call("/agents", "POST", {"name": "Rhea", "engine_id": "eng_codex", "space_ids": [space["id"]]}, 201)[1]
    assert not agent["ready"]
    api = f"/agents/{agent['id']}/chat/messages"
    seq = int(studio.call(api)[2]["X-Event-Seq"])
    first = studio.ticket()
    ws = await studio.subscribe(first, [f"agent:{agent['id']}"], seq)
    try:
        await reject_ticket(studio, first)
        result = studio.call("/engines/eng_codex/test", "POST", {"agent_id": agent["id"], "space_id": space["id"]})[1]
        assert result["ok"] and result["protocol_version"] == 1 and result["mcp_http"] and result["welcome_started"], result
        frames = await events_until(ws, lambda event: event["type"] == "message.completed")
        assert "".join(frame["data"]["append"] for frame in frames if frame["type"] == "message.delta") == "Welcome to Permission rejected.the F0 test space."
        assert text_of(frames[-1]["data"]) == "Welcome to Permission rejected.the F0 test space."
        assert studio.call(f"/agents/{agent['id']}")[1]["ready"]
    finally:
        await ws.close()
    print("PASS paired device → space → agent → engine probe → two welcome chunks", flush=True)

    repo = studio.directory / "repo"
    command(["git", "init", "-b", "main", str(repo)], studio.env)
    (repo / "fixture.txt").write_text("Worktree fixture")
    command(["git", "-C", str(repo), "add", "fixture.txt"], studio.env)
    command(["git", "-C", str(repo), "-c", "user.name=F0 test", "-c", "user.email=fixture@example.invalid",
             "commit", "-m", "Fixture baseline"], studio.env)
    source = studio.call(f"/spaces/{space['id']}/sources", "POST", {"kind": "repo", "name": "fixture", "path": str(repo)}, 201)[1]
    session = studio.call(f"/spaces/{space['id']}/sessions", "POST",
                          {"mode": "branch", "source_id": source["id"], "from_branch": "main"}, 201)[1]
    tree = studio.call(f"/spaces/{space['id']}/tree")[1]["repos"][0]["worktrees"][0]
    assert tree["id"] == session["worktree_id"] and Path(tree["path"], "fixture.txt").read_text() == "Worktree fixture"
    assert command(["git", "-C", str(repo), "branch", "--show-current"], studio.env).strip() == "main"
    sessions = f"/spaces/{space['id']}/sessions"
    catalog = studio.call(f"/sources/{source['id']}/branches")[1]
    assert catalog["current_branch"] == "main"
    assert next(branch for branch in catalog["items"] if branch["name"] == tree["branch"])["worktree_id"] == tree["id"]
    reused = studio.call(sessions, "POST", {"mode": "reuse", "source_id": source["id"], "worktree_id": tree["id"]}, 201)[1]
    assert reused["id"] != session["id"] and reused["worktree_id"] == tree["id"]
    command(["git", "-C", str(repo), "branch", "topic", "main"], studio.env)
    adopted = studio.call(sessions, "POST", {"mode": "existing", "source_id": source["id"], "branch": "topic"}, 201)[1]
    adopted_tree = next(item for item in studio.call(f"/spaces/{space['id']}/tree")[1]["repos"][0]["worktrees"] if item["id"] == adopted["worktree_id"])
    assert adopted_tree["branch"] == "topic" and Path(adopted_tree["path"], "fixture.txt").read_text() == "Worktree fixture"
    assert next(branch for branch in studio.call(f"/sources/{source['id']}/branches")[1]["items"] if branch["name"] == "topic")["worktree_id"] == adopted["worktree_id"]
    command(["git", "-C", str(repo), "rev-parse", "--verify", "refs/heads/topic"], studio.env)
    checkout = {"mode": "checkout", "source_id": source["id"], "branch": "main"}
    first_checkout, second_checkout = [result[1] for result in await asyncio.gather(*(
        asyncio.to_thread(studio.call, sessions, "POST", checkout, 201) for _ in range(2)
    ))]
    assert first_checkout["id"] != second_checkout["id"]
    assert first_checkout["worktree_id"] == second_checkout["worktree_id"] != tree["id"]
    print("PASS branch catalog, isolated worktree reuse and concurrent active checkout creation", flush=True)
    topic = f"session:{session['id']}"
    path = f"/sessions/{session['id']}/messages"
    seq = int(studio.call(path)[2]["X-Event-Seq"])
    ws = await studio.subscribe(studio.ticket(), [topic], seq)
    payload = {"text": "Run the test", "attachments": [
        {"name": "notes.txt", "kind": "file", "files": [{"path": "notes.txt", "data": "RmFrZSB0ZXN0IG5vdGVz"}]},
    ]}
    studio.call(path, "POST", {"text": "Bad path", "attachments": [
        {"name": "notes", "kind": "folder", "files": [{"path": "../notes.txt", "data": "YQ=="}]},
    ]}, 400, key="bad-path")
    first_answer = studio.call(path, "POST", payload, 202, key="turn-one")[1]
    assert first_answer["message"]["parts"][1]["name"] == "notes.txt"
    assert studio.call(path, "POST", payload, 202, key="turn-one")[1] == first_answer
    studio.call(path, "POST", {"text": "Different text"}, 409, key="turn-one")
    before = await events_until(ws, lambda event: event["type"] == "permission.requested")
    permission = before[-1]["data"]
    assert permission["state"] == "pending"
    ws.transport.abort()
    await ws.wait_closed()
    answer = f"/permissions/{permission['id']}/answer"
    hook = repo / ".git" / "hooks" / "post-checkout"
    hook.write_text('#!/bin/sh\ntouch "$F0_GIT_STARTED"\nuntil test -f "$F0_GIT_RELEASE"; do sleep 0.05; done\n')
    hook.chmod(0o755)
    git_started = Path(studio.env["F0_GIT_STARTED"])
    git_release = Path(studio.env["F0_GIT_RELEASE"])
    slow = asyncio.create_task(asyncio.to_thread(
        studio.call, f"/spaces/{space['id']}/sessions", "POST",
        {"mode": "branch", "source_id": source["id"], "from_branch": "main", "branch": "job/slow-fixture"}, 201,
    ))
    try:
        async with asyncio.timeout(5):
            while not git_started.exists():
                await asyncio.sleep(0.05)
        await asyncio.to_thread(studio.call, answer, "POST", {"option_id": "yes"})
        studio.call(answer, "POST", {"option_id": "yes"}, 409)
        ws = await studio.subscribe(studio.ticket(), [topic], before[-1]["seq"])
        after = await events_until(ws, lambda event: event["type"] == "message.completed")
        assert not slow.done(), "The turn must complete while Git still waits for its hook"
        assert any(frame["type"] == "permission.resolved" and frame["data"]["option_id"] == "yes" for frame in after)
        combined = before + after
        assert len({frame["seq"] for frame in combined}) == len(combined)
        assert [frame["seq"] for frame in combined] == sorted(frame["seq"] for frame in combined)
        assert [f["data"]["append"] for f in combined if f["type"] == "message.delta"] == ["Welcome to ", "the F0 test space."]
        assert text_of(after[-1]["data"]) == "Welcome to the F0 test space."
        await ws.send(json.dumps({"op": "resume", "after": before[-1]["seq"]}))
        async with asyncio.timeout(5):
            while json.loads(await ws.recv())["op"] != "resync_required":
                pass
    finally:
        git_release.touch()
        await ws.close()
        await slow
    print("PASS permission and streamed reply complete while Git is blocked in worktree creation", flush=True)
    print("PASS permission round trip, first-answer wins, idempotent send and exact-once WebSocket resume", flush=True)

    detached_source = studio.call(f"/spaces/{space['id']}/sources", "POST",
                                  {"kind": "repo", "name": "detached fixture", "path": str(repo)}, 201)[1]
    git_started.unlink()
    git_release.unlink()
    losing_request = asyncio.create_task(asyncio.to_thread(
        studio.call, sessions, "POST",
        {"mode": "branch", "source_id": detached_source["id"], "branch": "job/detached-fixture", "title": "Detached fixture"}, 404,
    ))
    try:
        async with asyncio.timeout(5):
            while not git_started.exists():
                await asyncio.sleep(0.05)
        await asyncio.to_thread(studio.call, f"/sources/{detached_source['id']}", "DELETE", expected=204)
    finally:
        git_release.touch()
        await losing_request
    assert not command(["git", "-C", str(repo), "branch", "--list", "job/detached-fixture"], studio.env).strip()
    assert all(session["title"] != "Detached fixture" for session in studio.call(sessions)[1]["items"])
    print("PASS source detached during Git work discards the uncommitted session and removes its branch", flush=True)

    second_session = studio.call(sessions, "POST", {"mode": "none", "title": "Goal discussion"}, 201)[1]
    goals = f"/sessions/{second_session['id']}/messages"
    studio.call(goals, "POST", {"text": "Discuss the next goal"}, 202, key="goals-one")
    goal_seq = int(studio.call(goals)[2]["X-Event-Seq"])
    ws = await studio.subscribe(studio.ticket(), [f"session:{second_session['id']}"], goal_seq)
    try:
        if not any(msg.get("state") == "completed" and msg["author"]["kind"] == "agent" for msg in studio.call(goals)[1]["items"]):
            asked = (await events_until(ws, lambda event: event["type"] == "permission.requested"))[-1]["data"]
            await asyncio.to_thread(studio.call, f"/permissions/{asked['id']}/answer", "POST", {"option_id": "yes"})
            await events_until(ws, lambda event: event["type"] == "message.completed")
    finally:
        await ws.close()
    assert not studio.call("/permissions")[1]["items"]
    assert studio.call(f"/agents/{agent['id']}/chat/model")[1]["items"] == []
    studio.call(f"/agents/{agent['id']}/chat/model", "POST", {"model_id": "unadvertised"}, 400)
    studio.stop()
    studio.start()
    assert any(text_of(msg) == "Welcome to Permission rejected.the F0 test space." for msg in studio.call(api)[1]["items"])
    assert any(text_of(msg) == "Welcome to the F0 test space." for msg in studio.call(path)[1]["items"])
    assert "Fake test notes" in (studio.directory / "prompts").read_text()
    assert any(text_of(msg) == "Welcome to the F0 test space." for msg in studio.call(goals)[1]["items"])
    assert not studio.call("/permissions")[1]["items"]
    print("PASS all three histories survive restart, read-only chats keep permission gates closed", flush=True)

    owner = studio.token
    studio.token = paired_second["token"]
    revoked_ticket = studio.ticket()
    studio.token = owner
    studio.call(f"/devices/{paired_second['device']['id']}", "DELETE", expected=204)
    await reject_ticket(studio, revoked_ticket)
    await asyncio.sleep(max(0, 30.2 - (time.monotonic() - ticket_start)))
    await reject_ticket(studio, expired)
    await reject_ticket(studio, owner)
    dbpath = studio.directory / "home" / ".legos" / "legos-rs.db"
    database = b"".join(path.read_bytes() for path in (dbpath, dbpath.with_name(dbpath.name + "-wal")) if path.is_file())
    daemon_log = studio.log.read_bytes()
    assert all(secret.encode() not in database and secret.encode() not in daemon_log
               for secret in [expired, first, revoked_ticket, owner])
    print("PASS ticket works once, expires in 30 s, honors revocation, and leaves no raw token in SQLite or server logs", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--studio", type=Path, required=True)
    parser.add_argument("--fakeengine", type=Path, required=True)
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="legos-f0-") as folder:
        directory = Path(folder)
        home = directory / "home"
        home.mkdir(mode=0o700)
        bin_dir = directory / "bin"
        bin_dir.mkdir()
        (bin_dir / "codex-acp").symlink_to(options.fakeengine.resolve())
        gh = bin_dir / "gh"
        gh.write_text("#!/bin/sh\necho Logged in to github.com\nexit 0\n")
        gh.chmod(0o755)
        fixture = directory / "turns.json"
        fixture.write_text(json.dumps({"Rhea": [[
            {"text": "Welcome to "}, {"sleep_ms": 250},
            {"permission": {"kind": "execute", "title": "Run test command"}},
            {"text": "the F0 test space."},
        ]]}))
        env = {**os.environ, "HOME": str(home), "PATH": f"{bin_dir}:/usr/bin:/bin", "LEGOS_FAKE_SCRIPT": str(fixture), "LEGOS_FAKE_PROMPT_LOG": str(directory / "prompts"),
               "F0_GIT_STARTED": str(directory / "git-started"), "F0_GIT_RELEASE": str(directory / "git-release")}
        studio = Studio(str(options.studio.resolve()), directory, env)
        try:
            asyncio.run(acceptance(studio))
        finally:
            studio.stop()


if __name__ == "__main__":
    main()
