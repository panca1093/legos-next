#!/usr/bin/env python3
"""Ask-mode check on real Antigravity: an approved edit writes the file, a denied edit does not.
Spends a few tokens. Needs `agy` signed in and daemon/target/debug/studio built.
Usage: python3 e2e/f10-ask-mode.py --yes-spend-tokens"""
import importlib.util
import pathlib
import subprocess
import sys
import tempfile
import time

if "--yes-spend-tokens" not in sys.argv:
    sys.exit("refusing to run without --yes-spend-tokens (sends real prompts to agy)")

spec = importlib.util.spec_from_file_location("smoke", pathlib.Path(__file__).with_name("f10-smoke.py"))
smoke = importlib.util.module_from_spec(spec)
spec.loader.exec_module(smoke)
BINARY = pathlib.Path(__file__).resolve().parents[1] / "daemon/target/debug/studio"
BUSY = ("queued", "starting", "running", "awaiting_permission", "cancelling")


def check(approve):
    name = "approve-check.txt" if approve else "deny-check.txt"
    data = pathlib.Path(tempfile.mkdtemp(prefix="agy-ask-"))
    d = smoke.Daemon(BINARY, data)
    try:
        d.call("/engines/eng_antigravity/test", "POST", {})
        space = d.call("/spaces", "POST", {"name": "ask mode"})["id"]
        agent = d.call("/engines/eng_antigravity/agent", "POST", {"space_id": space})["id"]
        d.call(f"/agents/{agent}/chat/messages", "POST",
               {"text": f"Create a file named {name} in your current directory containing exactly: hello. Then reply done."})
        prompts, deadline = 0, time.monotonic() + 150
        while time.monotonic() < deadline:
            for p in d.call("/permissions?state=pending")["items"]:
                want = "allow" if approve else "reject"
                option = next((o for o in p["options"] if want in o.get("kind", "")), p["options"][0])
                d.call(f"/permissions/{p['id']}/answer", "POST", {"option_id": option["optionId"]})
                prompts += 1
            run = next(iter(d.call(f"/runs?agent_id={agent}")["items"]), None)
            if run and run["state"] not in BUSY:
                break
            time.sleep(1)
        found = subprocess.run(["find", str(data), "-name", name], capture_output=True, text=True).stdout.split()
        assert prompts >= 1, "no permission prompt was raised for the edit"
        if approve:
            assert found and pathlib.Path(found[0]).read_text().strip() == "hello", f"approved edit not written: {found}"
        else:
            assert not found, f"denied edit still wrote {found}"
        print(f"PASS {'approved' if approve else 'denied'} edit: {prompts} prompt(s), file {'written' if found else 'absent'}")
    finally:
        d.stop()


check(True)
check(False)
