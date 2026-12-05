"""Send a deterministic local model response through real Pi and its ACP adapter."""

import argparse
import asyncio
from contextlib import ExitStack
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread

from probe import probe


class CompletionFixture(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        if self.path != "/v1/chat/completions":
            self.send_error(404)
            return
        size = int(self.headers.get("Content-Length", "0"))
        if not 0 < size <= 1_000_000:
            self.send_error(400)
            return
        request = json.loads(self.rfile.read(size))
        tools = {tool["function"]["name"] for tool in request.get("tools", [])}
        results = [message.get("content", "") for message in request["messages"] if message["role"] == "tool"]
        ping = next((tool for tool in sorted(tools) if tool.startswith(("mcp__legos", "mcp_legos")) and tool.endswith("_ping")), None)
        delta = {"role": "assistant"}
        reason = "stop"
        if len(results) >= 2:
            delta["content"] = "pong"
        elif ping or ("tool_search" in tools and not results):
            name, arguments = (ping, {}) if ping else ("tool_search", {"query": "ping"})
            delta["tool_calls"] = [{
                "index": 0, "id": f"fixture-{len(results)}", "type": "function",
                "function": {"name": name, "arguments": json.dumps(arguments)},
            }]
            reason = "tool_calls"
        else:
            delta["content"] = "Factory ping not exposed"
        event = {"id": "fixture", "object": "chat.completion.chunk", "created": 1,
                 "model": "fixture", "choices": [{"index": 0, "delta": delta, "finish_reason": reason}]}
        payload = f"data: {json.dumps(event)}\n\ndata: [DONE]\n\n".encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("adapter", type=Path)
    parser.add_argument("pi_package", type=Path)
    args = parser.parse_args()
    with ExitStack() as stack:
        profile = Path(stack.enter_context(TemporaryDirectory(prefix="legos-pi-fixture-")))
        server = stack.enter_context(ThreadingHTTPServer(("127.0.0.1", 0), CompletionFixture))
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        stack.callback(thread.join)
        stack.callback(server.shutdown)
        os.environ["PI_CODING_AGENT_DIR"] = str(profile)
        os.environ["PI_ACP_PI_PACKAGE_DIR"] = str(args.pi_package.resolve())
        os.environ["PI_ACP_MODEL"] = "legos-fixture/fixture"
        (profile / "models.json").write_text(json.dumps({"providers": {"legos-fixture": {
            "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
            "api": "openai-completions", "apiKey": "local-fixture", "models": [{"id": "fixture"}],
        }}}))
        command = [str(args.adapter.resolve())]
        return 0 if asyncio.run(probe("pi", command, "ping", True)) else 1


if __name__ == "__main__":
    raise SystemExit(main())
