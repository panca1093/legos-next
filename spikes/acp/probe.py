#!/usr/bin/env python3
import argparse
import asyncio
from contextlib import ExitStack, suppress
from collections import Counter
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
from tempfile import TemporaryDirectory
from threading import Event, Thread


ENGINES = {
    "claude": ["claude-agent-acp"],
    "codex": ["codex-acp"],
    "gemini": ["gemini", "--acp"],
    "antigravity": ["agy", "acp", "--process-per-session"],
    "pi": ["pi-acp"],
}


def start_mcp(stack):
    token = secrets.token_urlsafe(24)
    called = Event()
    requests = Counter()

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_GET(self):
            self.send_error(405)

        def do_POST(self):
            if self.path != "/mcp" or self.headers.get("Authorization") != f"Bearer {token}":
                self.send_error(401)
                return
            try:
                size = int(self.headers.get("Content-Length", "0"))
                if not 0 < size <= 65536:
                    raise ValueError("invalid length")
                message = json.loads(self.rfile.read(size))
                method = message["method"]
                requests[method] += 1
            except (ValueError, KeyError, TypeError):
                self.send_error(400)
                return

            if "id" not in message:
                self.send_response(202)
                self.end_headers()
                return

            if method == "initialize":
                result = {
                    "protocolVersion": message["params"]["protocolVersion"],
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "legos-spike", "version": "0.1.0"},
                }
            elif method == "tools/list":
                result = {"tools": [{
                    "name": "ping", "description": "Return pong",
                    "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
                }]}
            elif method == "tools/call" and message.get("params", {}).get("name") == "ping":
                called.set()
                result = {"content": [{"type": "text", "text": "pong"}]}
            elif method == "ping":
                result = {}
            else:
                self.respond({"id": message["id"], "error": {"code": -32601, "message": "Method not found"}})
                return
            self.respond({"id": message["id"], "result": result})

        def respond(self, message):
            data = json.dumps({"jsonrpc": "2.0", **message}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    server = stack.enter_context(ThreadingHTTPServer(("127.0.0.1", 0), Handler))
    thread = Thread(target=server.serve_forever, daemon=True)
    thread.start()
    stack.callback(thread.join)
    stack.callback(server.shutdown)
    return {
        "type": "http", "name": "legos-spike", "url": f"http://127.0.0.1:{server.server_port}/mcp",
        "headers": [{"name": "Authorization", "value": f"Bearer {token}"}],
    }, called, requests


async def probe(engine, command, mode, use_profile):
    stage = "spawn"
    try:
        with ExitStack() as stack:
            cwd = stack.enter_context(TemporaryDirectory(prefix="legos-acp-"))
            env = os.environ.copy()
            if not use_profile:
                for key in ("ANTHROPIC_API_KEY", "OPENAI_API_KEY", "CODEX_API_KEY", "GEMINI_API_KEY", "GOOGLE_API_KEY"):
                    env.pop(key, None)
                for key, name in (
                    ("CLAUDE_CONFIG_DIR", ".claude"), ("CODEX_HOME", ".codex"),
                    ("GEMINI_CLI_HOME", ".gemini"), ("PI_CODING_AGENT_DIR", ".pi"),
                ):
                    path = Path(cwd, name)
                    path.mkdir()
                    env[key] = str(path)

            if engine == "antigravity" and not use_profile:
                command = [*command, "--app-data-dir", str(Path(cwd, "agy")),
                           "--gemini-dir", str(Path(cwd, ".gemini")), "--disable-telemetry"]

            process = await asyncio.create_subprocess_exec(
                *command, cwd=cwd, env=env, stdin=asyncio.subprocess.PIPE,
                stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.DEVNULL,
                limit=16 * 1024 * 1024,
            )
            request_id = 0
            permission_requests = 0

            async def send(message):
                process.stdin.write((json.dumps({"jsonrpc": "2.0", **message}) + "\n").encode())
                await process.stdin.drain()

            async def call(method, params, timeout=12):
                nonlocal request_id, stage, permission_requests
                request_id += 1
                stage = method
                await send({"id": request_id, "method": method, "params": params})
                async with asyncio.timeout(timeout):
                    while line := await process.stdout.readline():
                        reply = json.loads(line)
                        if "method" in reply:
                            if reply.get("method") == "session/request_permission":
                                permission_requests += 1
                                params = reply.get("params", {})
                                tool = params.get("toolCall", {})
                                title = str(tool.get("title", ""))
                                expected = title == "Run mcp_legos-spike_ping"
                                option = next((o for o in params.get("options", []) if o.get("kind") == "allow_once"), None)
                                if mode == "ping" and tool.get("kind") == "other" and expected and option:
                                    await send({"id": reply["id"], "result": {"outcome": {
                                        "outcome": "selected", "optionId": option["optionId"],
                                    }}})
                                    continue
                            if "id" in reply:
                                await send({"id": reply["id"], "error": {
                                    "code": -32601, "message": "Unsupported by M0 probe",
                                }})
                            continue
                        if reply.get("id") != request_id:
                            continue
                        if "error" in reply:
                            error = reply["error"]
                            description = json.dumps(error).lower()
                            markers = ("auth", "login", "credential", "api key", "trust", "sandbox", "permission", "network")
                            details = ", ".join(marker for marker in markers if marker in description)
                            raise RuntimeError(f"RPC error {error.get('code')}" + (f" ({details})" if details else ""))
                        return reply["result"]
                raise RuntimeError("agent closed stdout")

            try:
                result = await call("initialize", {
                    "protocolVersion": 1, "clientCapabilities": {},
                    "clientInfo": {"name": "legos-spike", "version": "0.1.0"},
                })
                if result["protocolVersion"] != 1:
                    raise RuntimeError(f"peer negotiated ACP {result['protocolVersion']}")
                print(f"{engine}: ACP v1, capabilities={json.dumps(result.get('agentCapabilities', {}))}", flush=True)
                if mode == "handshake":
                    return True

                server, called, mcp_requests = start_mcp(stack)
                session = await call("session/new", {"cwd": cwd, "mcpServers": [server]})
                print(f"{engine}: accepted session/new with an HTTP MCP server", flush=True)
                if mode == "session":
                    return True

                await call("session/prompt", {
                    "sessionId": session["sessionId"],
                    "prompt": [{"type": "text", "text": "Find the Factory MCP server named legos-spike. Use MCP tool discovery if needed. Call its ping tool once and report the result. Do not use the terminal or edit files."}],
                }, timeout=60)
                if not called.is_set():
                    methods = {key: mcp_requests[key] for key in ("initialize", "tools/list", "tools/call")}
                    raise RuntimeError(f"no authenticated ping; MCP activity: {methods}; permissions: {permission_requests}")
                print(f"{engine}: authenticated factory MCP ping received", flush=True)
                return True
            finally:
                if process.returncode is None:
                    with suppress(ProcessLookupError):
                        process.terminate()
                    try:
                        await asyncio.wait_for(process.wait(), 2)
                    except TimeoutError:
                        with suppress(ProcessLookupError):
                            process.kill()
                        await process.wait()
    except (OSError, RuntimeError, KeyError, ValueError, TimeoutError) as exc:
        print(f"{engine}: {stage} failed ({str(exc) or type(exc).__name__})", flush=True)
        return False


def main():
    parser = argparse.ArgumentParser(description="Probe ACP v1 and HTTP MCP without changing Legos state.")
    parser.add_argument("engine", choices=ENGINES)
    parser.add_argument("--executable", help="Specify an installed adapter binary.")
    parser.add_argument("--mode", choices=("handshake", "session", "ping"), default="handshake")
    parser.add_argument("--use-profile", action="store_true", help="Use installed engine credentials and profiles.")
    args = parser.parse_args()
    command = ENGINES[args.engine].copy()
    if args.executable:
        command[0] = str(Path(args.executable).resolve())
    raise SystemExit(not asyncio.run(probe(args.engine, command, args.mode, args.use_profile)))


if __name__ == "__main__":
    main()
