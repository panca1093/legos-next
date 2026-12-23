#!/usr/bin/env python3
"""F4 acceptance: memory REST, events, retrieval into a prompt, agent tools, and daemon RSS around the embedder.

Needs the model files (config.json, model_quantized.onnx, tokenizer*.json, special_tokens_map.json) in --model.
Usage: python3 e2e/f4.py --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine --model DIR [--wait-unload]
"""

import argparse
import asyncio
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from f0 import Studio, events_until, text_of  # noqa: E402


def rss_mb(proc):
    return int(subprocess.run(["ps", "-o", "rss=", "-p", str(proc.pid)], capture_output=True, text=True).stdout) / 1024


async def acceptance(studio, wait_unload):
    studio.start()
    code = re.search(r"Pairing code \(10 minutes\): ([A-Z0-9]{6})", studio.init)[1]
    studio.token = studio.pair(code)["token"]
    space = studio.call("/spaces", "POST", {"name": "Memory"}, 201)[1]
    other = studio.call("/spaces", "POST", {"name": "Other"}, 201)[1]
    agent = studio.call("/agents", "POST", {"name": "Rhea", "engine_id": "eng_codex", "space_ids": [space["id"]]}, 201)[1]
    studio.call("/engines/eng_codex/test", "POST", {"agent_id": agent["id"], "space_id": space["id"]})
    seq = int(studio.call("/memory")[2]["X-Event-Seq"])
    ws = await studio.subscribe(studio.ticket(), [f"space:{space['id']}", "node"], seq)
    rss = {"before load": rss_mb(studio.proc)}

    scope = {"scope": "space", "scope_id": space["id"]}
    studio.call("/memory", "POST", {"scope": "galaxy", "title": "x", "body": ""}, 400)
    studio.call("/memory", "POST", {"scope": "space", "title": "x", "body": ""}, 400)
    studio.call("/memory", "POST", {"scope": "space", "scope_id": "spc_missing", "title": "x", "body": ""}, 404)
    studio.call("/memory", "POST", {**scope, "title": "t" * 129, "body": ""}, 400)
    studio.call("/memory", "POST", {**scope, "title": "t", "body": "b" * 4001}, 400)
    _, deploy, headers = studio.call("/memory", "POST", {**scope, "title": "Deploy window", "body": "Deploy ke production hanya hari Selasa"}, 201)
    assert deploy["state"] == "saved" and deploy["saved_by"] == "you" and deploy["scope_key"] == f"space:{space['id']}" and headers["ETag"]
    studio.call("/memory", "POST", {**scope, "title": "Rice", "body": "Resep nasi goreng pakai kecap manis"}, 201)
    pinned = studio.call("/memory", "POST", {**scope, "title": "Always", "body": "Reply in Bahasa Indonesia", "pinned": True}, 201)[1]
    studio.call("/memory", "POST", {"scope": "space", "scope_id": other["id"], "title": "Elsewhere", "body": "Deploy ke production pakai blue pipeline"}, 201)
    studio.call("/memory", "POST", {"scope": "user", "title": "Prefs", "body": "Short answers"}, 201)
    for _ in range(80):
        if rss_mb(studio.proc) > rss["before load"] + 150:
            break
        time.sleep(0.5)
    else:
        raise AssertionError("the embedder never loaded (RSS did not grow by 150 MB in 40 s)")
    time.sleep(1)
    rss["after load"] = rss_mb(studio.proc)

    listed = studio.call(f"/memory?scope=space&scope_id={space['id']}")[1]["items"]
    assert [n["title"] for n in listed] == ["Deploy window", "Rice", "Always"]
    assert [n["title"] for n in studio.call(f"/memory?scope=space&scope_id={space['id']}&q=NASI")[1]["items"]] == ["Rice"]
    assert studio.call("/memory?q=%25")[1]["items"] == []
    print("PASS create validates scope, size and ownership; list filters by scope and substring", flush=True)

    got, headers = studio.call(f"/memory/{deploy['id']}")[1:]
    studio.call(f"/memory/{deploy['id']}", "PATCH", {"pinned": True}, 412, headers={"If-Match": '"stale"'})
    patched, new = studio.call(f"/memory/{deploy['id']}", "PATCH", {"body": "Deploy ke production hanya hari Selasa dan Kamis"}, 200, headers={"If-Match": headers["ETag"]})[1:]
    assert patched["body"].endswith("Kamis") and new["ETag"] != headers["ETag"]
    studio.call(f"/memory/{deploy['id']}", "PATCH", {"title": ""}, 400, headers={"If-Match": new["ETag"]})
    print("PASS edit needs a fresh If-Match and changes the ETag", flush=True)

    mem_session = studio.call(f"/spaces/{space['id']}/sessions", "POST", {"mode": "none", "title": "Memory session"}, 201)[1]
    turns = f"/sessions/{mem_session['id']}/messages"
    studio.call(turns, "POST", {"text": "kapan boleh deploy ke production?"}, 202, key="ask-1")
    log = studio.directory / "prompts"
    for _ in range(100):
        if log.exists() and "Task\nkapan boleh deploy ke production?" in log.read_text():
            break
        time.sleep(0.1)
    prompt = log.read_text().split("Task\nkapan boleh deploy ke production?")[0]
    memory = prompt.split("<memory>\n")[-1]
    assert "Deploy window: Deploy ke production hanya hari Selasa dan Kamis" in memory, prompt
    assert "Always: Reply in Bahasa Indonesia" in memory, "pinned notes are always included"
    assert "blue pipeline" not in prompt, "another space's note must never reach the prompt"
    uses = studio.call(f"/memory/{deploy['id']}")[1]["uses"]
    assert uses >= 1
    print("PASS the matching note and the pinned note reach the next prompt, another space's note does not, uses counts it", flush=True)

    studio.call(turns, "POST", {"text": "remember the staging port"}, 202, key="ask-mcp")
    for _ in range(100):
        replies = [text_of(m) for m in studio.call(turns)[1]["items"] if m["author"]["kind"] == "agent" and m.get("state") == "completed"]
        if len(replies) >= 2:
            break
        time.sleep(0.1)
    assert not [n for n in studio.call("/memory")[1]["items"] if n["saved_by"] == f"agent:{agent['id']}"], "an unverified space note waits for the owner"
    [proposal] = studio.call(f"/memory?scope=space&scope_id={space['id']}&review=pending")[1]["items"]
    assert proposal["body"] == "Staging uses port 9000" and proposal["saved_by"] == f"agent:{agent['id']}" and proposal["state"] == "pending"
    studio.call(f"/memory/{proposal['id']}/review", "POST", {"decision": "approve"}, 200)
    [approved] = [n for n in studio.call("/memory")[1]["items"] if n["saved_by"] == f"agent:{agent['id']}"]
    assert approved["id"] == proposal["id"] and approved["state"] == "saved"
    assert "Deploy window" in " ".join(replies) and "Staging uses port 9000" not in " ".join(replies), replies
    print("PASS memory_save waits for the owner's approval and memory_search works through the studio MCP tools", flush=True)

    studio.call(f"/memory/{pinned['id']}", "DELETE", expected=204)
    studio.call(f"/memory/{pinned['id']}", expected=404)
    studio.call(f"/agents/{agent['id']}", "PATCH", {"memory_on": False}, 200, headers={"If-Match": studio.call(f"/agents/{agent['id']}")[2]["ETag"]})
    studio.call(turns, "POST", {"text": "second question about deploy"}, 202, key="ask-2")
    time.sleep(2)
    last = (studio.directory / "prompts").read_text().split("Task\nsecond question about deploy")[0][-800:]
    assert "<memory>" not in last.split("Agent:")[-1], "memory off must inject nothing"
    print("PASS memory off injects nothing", flush=True)

    events = await events_until(ws, lambda e: e["type"] == "memory.deleted")
    kinds = [e["type"] for e in events]
    assert kinds.count("memory.saved") >= 4 and kinds[-1] == "memory.deleted" and events[-1]["data"] == {"note_id": pinned["id"]}
    assert any(e["topic"] == "node" and e["data"].get("scope_key") == "user" for e in events)
    print("PASS memory.saved and memory.deleted arrive on the space topic, user notes on node", flush=True)
    await ws.close()

    rss["after unload"] = None
    if wait_unload:
        trace = []
        for minute in range(1, 12):
            time.sleep(60)
            trace.append(round(rss_mb(studio.proc)))
        print("RSS MB per idle minute", trace, flush=True)
        rss["after unload"] = trace[-1]
    print("RSS MB", json.dumps({k: round(v) if v else v for k, v in rss.items()}), flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--studio", type=Path, required=True)
    parser.add_argument("--fakeengine", type=Path, required=True)
    parser.add_argument("--model", type=Path, required=True)
    parser.add_argument("--wait-unload", action="store_true", help="wait 11 minutes for the idle unload and print RSS afterwards")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="legos-f4-") as folder:
        directory = Path(folder)
        home = directory / "home"
        home.mkdir(mode=0o700)
        bin_dir = directory / "bin"
        bin_dir.mkdir()
        (bin_dir / "codex-acp").symlink_to(options.fakeengine.resolve())
        fixture = directory / "turns.json"
        fixture.write_text(json.dumps({"Rhea": [
            [{"text": "Welcome."}],
            [
                {"mcp": "memory_save", "args": {"title": "Staging port", "body": "Staging uses port 9000", "scope": "space"}},
                {"mcp": "memory_search", "args": {"query": "which port does staging use"}},
                {"text": "Noted."},
            ],
            [{"text": "Again."}],
        ]}))
        env = {**os.environ, "HOME": str(home), "PATH": f"{bin_dir}:/usr/bin:/bin", "LEGOS_FAKE_SCRIPT": str(fixture), "LEGOS_FAKE_PROMPT_LOG": str(directory / "prompts")}
        studio = Studio(str(options.studio.resolve()), directory, env)
        models = home / ".legos" / "models"
        models.mkdir(parents=True)
        (models / "multilingual-e5-small").symlink_to(options.model.resolve())
        try:
            asyncio.run(acceptance(studio, options.wait_unload))
        except BaseException:
            print(studio.log.read_text()[-3000:], file=sys.stderr)
            raise
        finally:
            studio.stop()


if __name__ == "__main__":
    main()
