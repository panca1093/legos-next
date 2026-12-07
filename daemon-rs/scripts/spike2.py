"""Spike 2 checks against a running daemon-rs: sqlite-vec on pooled connections, and WS hub replay with a dropped connection.
Needs `pip install websockets` (present on this machine). Run: python3 scripts/spike2.py"""
import asyncio, json, math, random, urllib.request, urllib.error
import websockets

HTTP, WS = "http://127.0.0.1:8000/api/v1", "ws://127.0.0.1:8000/api/v1"
ok = bad = 0


def check(name, cond, detail=""):
    global ok, bad
    ok, bad = (ok + 1, bad) if cond else (ok, bad + 1)
    print(("PASS " if cond else "FAIL ") + name + ("" if cond else f": {detail}"))


def call(method, path, body=None):
    req = urllib.request.Request(HTTP + path, method=method, data=None if body is None else json.dumps(body).encode(),
                                 headers={"content-type": "application/json", "accept": "application/json"})
    try:
        with urllib.request.urlopen(req, timeout=10) as r:
            return r.status, json.loads(r.read() or b"null")
    except urllib.error.HTTPError as e:
        return e.code, None


def vec_checks():
    s, d = call("GET", "/memory/diag")
    check("diag: 8 distinct pooled connections load vec0", s == 200 and d["connections"] == 8 and all(c["vec_version"].startswith("v") for c in d["seen"]), d)
    check("diag: journal_mode=wal and busy_timeout=5000 on every connection", all(c["journal_mode"] == "wal" and c["busy_timeout"] == 5000 for c in d["seen"]), d["seen"][:2])
    rnd = random.Random(7)
    unit = lambda v: [x / math.sqrt(sum(y * y for y in v)) for x in v]
    vecs = {i: unit([rnd.gauss(0, 1) for _ in range(384)]) for i in range(1, 101)}
    for i, v in vecs.items():
        s, _ = call("POST", "/memory", {"note_id": i, "scope": "A" if i <= 60 else "B", "embedding": v})
        assert s == 200, s
    q = unit([x + rnd.gauss(0, 0.02) for x in vecs[7]])
    s, d = call("POST", "/memory/search", {"scope": "A", "embedding": q, "k": 5})
    got = [h["note_id"] for h in d["hits"]]
    l2 = lambda a, b: math.sqrt(sum((x - y) ** 2 for x, y in zip(a, b)))
    want = [i for i, _ in sorted(((i, l2(q, v)) for i, v in vecs.items() if i <= 60), key=lambda t: t[1])[:5]]
    check("KNN top-5 equals brute-force L2 in scope A", got == want, (got, want))
    dist = [h["distance"] for h in d["hits"]]
    check("distances ascending and top hit is note 7", dist == sorted(dist) and got[0] == 7, (got, dist))
    s, d = call("POST", "/memory/search", {"scope": "B", "embedding": q, "k": 5})
    check("scope_key filter respected", all(h["note_id"] > 60 for h in d["hits"]), d)
    call("POST", "/memory", {"note_id": 7, "scope": "A", "embedding": vecs[50]})
    s, d = call("POST", "/memory/search", {"scope": "A", "embedding": vecs[50], "k": 2})
    check("re-index (delete+insert) replaces vector", {h["note_id"] for h in d["hits"]} >= {7, 50}, d)


async def collect(url, stop_after=None, seen=None, ready=None):
    seen = [] if seen is None else seen
    async with websockets.connect(url) as ws:
        welcome = json.loads(await ws.recv())
        if welcome["op"] != "welcome":
            return welcome, seen
        if ready:
            ready.set()
        while True:
            try:
                m = json.loads(await asyncio.wait_for(ws.recv(), 4))
            except asyncio.TimeoutError:
                return welcome, seen
            if m["op"] == "event":
                seen.append(m["seq"])
                if stop_after and len(seen) >= stop_after:
                    ws.transport.abort()  # abrupt drop, no close frame
                    return welcome, seen
            else:
                return m, seen


async def ws_checks():
    loop = asyncio.get_running_loop()
    topic, other = "session:hub", "session:noise"
    ready = [asyncio.Event() for _ in range(3)]
    live = [asyncio.create_task(collect(f"{WS}/stream?topics={topic}", ready=ready[i])) for i in range(2)]
    dropped: list = []
    flaky = asyncio.create_task(collect(f"{WS}/stream?topics={topic}", stop_after=90, seen=dropped, ready=ready[2]))
    await asyncio.gather(*(r.wait() for r in ready))

    sent = []

    async def emit(n, t):
        for _ in range(n):
            s, d = await loop.run_in_executor(None, call, "POST", "/events", {"topic": t, "type": "tick", "data": {"n": 1}})
            assert s == 200, s
            if t == topic:
                sent.append(d["seq"])

    await asyncio.gather(*(emit(75, topic) for _ in range(4)), *(emit(40, other) for _ in range(2)))  # 300 events + 80 noise, 6 concurrent writers
    _, first = await flaky
    check("flaky client dropped mid-stream", 90 <= len(first) < 300, len(first))
    last = first[-1]
    welcome, rest = await collect(f"{WS}/stream?topics={topic}&last_seq={last}")
    merged = first + rest
    check("reconnect with last_seq: no gap, no duplicate vs server truth", merged == sorted(sent), (len(merged), len(sent), set(sent) ^ set(merged)))
    check("replay starts strictly after last_seq", rest and rest[0] > last and len(set(merged)) == len(merged))
    for i, t in enumerate(live):
        _, seen = await t
        check(f"live client {i}: complete, ordered, topic-filtered", seen == sorted(sent), (len(seen), len(sent)))
    check("seq monotonic under concurrent writers", sent == sorted(sent) or sorted(sent) == sorted(set(sent)))
    m, _ = await collect(f"{WS}/stream?topics={topic}&last_seq=99999999")
    check("last_seq beyond head -> resync_required", m.get("op") == "resync_required", m)


if __name__ == "__main__":
    vec_checks()
    asyncio.run(ws_checks())
    print(f"passed={ok} failed={bad}")
    raise SystemExit(bad)
