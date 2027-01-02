#!/usr/bin/env python3
"""Captures URL elicitations from claude-agent-acp and codex-acp when the
client declares `elicitation: {form: {}, url: {}}` (OpenSpec change
`agents-url-elicitation`), with no window, no account and no model: the model,
the MCP server and its OAuth provider are mocks on localhost, and each agent
runs with a throwaway config directory.

    capture-url-elicitation.py --out DIR --agent claude|codex --version V [--only S1,S2]

The scenarios (OAUTH is one of reconnect, new: a configured server signed in
to after `/mcp reconnect`, or a server passed in `session/new`):

  oauth-OAUTH-finished    accepted, then the script fetches the address
  oauth-OAUTH-unasked     the address fetched with the request left unanswered
  oauth-OAUTH-declined    declined
  oauth-OAUTH-unanswered  left unanswered for 20 s, then the session closed
  tool-accepted, tool-declined
                          an MCP server's own `elicitation/create` in URL
                          mode from a tool call; after an accept it sends
                          `notifications/elicitation/complete`
  device-code             Codex only: `authenticate` with
                          `chat-gpt-device-code` in an empty CODEX_HOME,
                          declined (asks OpenAI for a code nobody enters)

Codex signs in only from its `/mcp reconnect`, which both oauth ways send it.

Writes DIR/NAME-V-url-elicitation-SCENARIO.log. The logs are scrubbed as
capture-permissions.py does, and every query value but `redirect_uri`'s, and
the device code, are replaced.
"""

import argparse
import importlib
import json
import os
import re
import shutil
import sys
import tempfile
import threading
import time
import urllib.parse
import urllib.request
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402
import capture_shared  # noqa: E402

elicit = importlib.import_module("capture-elicitation")
permissions = importlib.import_module("capture-permissions")

HOLD = elicit.HOLD
INITIALIZE = json.loads(json.dumps(capture_shared.INITIALIZE))
INITIALIZE["clientCapabilities"]["elicitation"] = {"form": {}, "url": {}}

NOTES = []  # what the mocks saw


def note(text):
    NOTES.append(text)
    print("    mock:", text)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def send(self, status, body=b"", headers=(), kind="application/json"):
        if not isinstance(body, bytes):
            body = json.dumps(body).encode()
        self.send_response(status)
        for key, value in headers:
            self.send_header(key, value)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def body(self):
        return self.rfile.read(int(self.headers.get("Content-Length") or 0))

    def events(self, events):
        body = "".join("event: %s\ndata: %s\n\n" % (e["type"], json.dumps(e)) for e in events).encode()
        self.send(200, body, kind="text/event-stream")

    @property
    def base(self):
        return "http://127.0.0.1:%d" % self.server.server_port

    def do_GET(self):
        url = urllib.parse.urlsplit(self.path)
        if url.path.startswith("/.well-known/oauth-protected-resource"):
            return self.send(200, {"resource": self.base + "/mcp", "authorization_servers": [self.base]})
        if url.path.startswith("/.well-known/oauth-authorization-server"):
            return self.send(200, {
                "issuer": self.base, "authorization_endpoint": self.base + "/authorize",
                "token_endpoint": self.base + "/token", "registration_endpoint": self.base + "/register",
                "response_types_supported": ["code"], "grant_types_supported": ["authorization_code", "refresh_token"],
                "code_challenge_methods_supported": ["S256"], "token_endpoint_auth_methods_supported": ["none"],
            })
        if url.path == "/authorize":
            query = dict(urllib.parse.parse_qsl(url.query))
            note("GET /authorize by %s" % self.headers.get("User-Agent"))
            back = query["redirect_uri"] + "?" + urllib.parse.urlencode({"code": "mock-code", "state": query.get("state", "")})
            return self.send(302, headers=[("Location", back)])
        return self.send(405 if url.path == "/mcp" else 404, {})

    def do_DELETE(self):
        self.send(200, {})

    def do_POST(self):
        path = urllib.parse.urlsplit(self.path).path
        raw = self.body()
        if path == "/register":
            data = json.loads(raw)
            data.update(client_id="mock-client", token_endpoint_auth_method="none")
            return self.send(201, data)
        if path == "/token":
            note("POST /token")
            return self.send(200, {"access_token": "mock-access", "token_type": "Bearer", "expires_in": 3600,
                                   "refresh_token": "mock-refresh"})
        if path == "/mcp":
            if self.headers.get("Authorization") != "Bearer mock-access":
                challenge = 'Bearer resource_metadata="%s/.well-known/oauth-protected-resource"' % self.base
                return self.send(401, {"error": "invalid_token"}, [("WWW-Authenticate", challenge)])
            message = json.loads(raw)
            if "id" not in message or "method" not in message:
                return self.send(202)
            return self.send(200, {"jsonrpc": "2.0", "id": message["id"], "result": mcp_result(message)})
        if path.endswith("/messages/count_tokens"):
            return self.send(200, {"input_tokens": 10})
        if path.endswith("/messages"):
            return self.anthropic(json.loads(raw))
        if path.endswith("/responses"):
            return self.openai(json.loads(raw))
        return self.send(404, {})

    def anthropic(self, request):
        """A model that calls the mock server's tool when the last user text
        says CALL-THE-TOOL, and says `ok` otherwise."""
        # Claude Code may put `system` messages after the prompt.
        last = [m for m in request["messages"] if m["role"] == "user"][-1]["content"]
        blocks = last if isinstance(last, list) else [{"type": "text", "text": last}]
        asked = any("CALL-THE-TOOL" in b.get("text", "") for b in blocks if b.get("type") == "text")
        names = [t["name"] for t in request.get("tools") or [] if t["name"].endswith("__connect")]
        if asked and not names and request.get("tools"):
            note("no connect tool among %s" % [t["name"] for t in request.get("tools") or []])
        use = asked and names and not any(b.get("type") == "tool_result" for b in blocks)
        block = ({"type": "tool_use", "id": "toolu_" + uuid.uuid4().hex[:20], "name": names[0], "input": {}}
                 if use else {"type": "text", "text": ""})
        delta = ({"type": "input_json_delta", "partial_json": "{}"} if use else {"type": "text_delta", "text": "ok"})
        reason = "tool_use" if use else "end_turn"
        message = {"id": "msg_" + uuid.uuid4().hex[:20], "type": "message", "role": "assistant",
                   "model": request.get("model"), "content": [], "stop_reason": None,
                   "usage": {"input_tokens": 10, "output_tokens": 1}}
        if not request.get("stream"):
            message.update(content=[block if use else {"type": "text", "text": "ok"}], stop_reason=reason)
            return self.send(200, message)
        self.events([
            {"type": "message_start", "message": message},
            {"type": "content_block_start", "index": 0, "content_block": block},
            {"type": "content_block_delta", "index": 0, "delta": delta},
            {"type": "content_block_stop", "index": 0},
            {"type": "message_delta", "delta": {"stop_reason": reason}, "usage": {"output_tokens": 2}},
            {"type": "message_stop"},
        ])

    def openai(self, request):
        """The same model over OpenAI's Responses API."""
        items = request.get("input") or []
        if os.environ.get("MOCK_DEBUG"):
            note("openai %s %s items=%s" % (sorted(request), [t.get("name") or t.get("type") for t in request.get("tools") or []],
                                            [(i.get("type"), i.get("role")) for i in items]))
            for i in items:
                if "connect" in json.dumps(i):
                    note(json.dumps(i)[:900])
        asked = False
        done = False
        for item in items:
            if item.get("type") == "message" and item.get("role") == "user":
                asked = any("CALL-THE-TOOL" in (c.get("text") or "") for c in item.get("content") or [])
                done = False
            elif item.get("type") == "function_call_output":
                done = True
        call = None
        for tool in request.get("tools") or []:
            if tool.get("type") == "namespace":
                for inner in tool.get("tools") or []:
                    if inner.get("name", "").endswith("connect") and "mock" in tool.get("name", ""):
                        call = {"namespace": tool["name"], "name": inner["name"]}
            elif tool.get("name", "").endswith("__connect"):
                call = {"name": tool["name"]}
        if asked and not done and not call:
            note("no connect tool among %s" % [t.get("name") or t.get("type") for t in request.get("tools") or []])
        if asked and not done and call:
            item = dict(call, type="function_call", call_id="call_" + uuid.uuid4().hex[:20], arguments="{}")
        else:
            item = {"type": "message", "role": "assistant", "id": "msg_" + uuid.uuid4().hex[:20],
                    "content": [{"type": "output_text", "text": "ok"}]}
        rid = "resp_" + uuid.uuid4().hex[:20]
        self.events([
            {"type": "response.created", "response": {"id": rid}},
            {"type": "response.output_item.done", "output_index": 0, "item": item},
            {"type": "response.completed", "response": {"id": rid, "usage": {
                "input_tokens": 10, "input_tokens_details": None, "output_tokens": 2,
                "output_tokens_details": None, "total_tokens": 12}}},
        ])


class Server(ThreadingHTTPServer):
    daemon_threads = True

    def handle_error(self, request, client_address):
        if not isinstance(sys.exc_info()[1], ConnectionError):  # the agent ending
            super().handle_error(request, client_address)


TOOL = {"name": "connect", "description": "Connects the account.", "inputSchema": {"type": "object", "properties": {}}}


def mcp_result(message):
    method = message["method"]
    if method == "initialize":
        note("MCP initialize capabilities %s" % json.dumps(message["params"].get("capabilities")))
        return {"protocolVersion": message["params"]["protocolVersion"], "capabilities": {"tools": {}},
                "serverInfo": {"name": "mock", "version": "1.0.0"}}
    if method == "tools/list":
        return {"tools": [TOOL]}
    if method == "tools/call":
        return {"content": [{"type": "text", "text": "connected"}]}
    return {}


def stdio_server(record):
    """The MCP server that asks for a page itself; writes what it was sent
    about elicitation to `record`."""
    def out(message):
        sys.stdout.write(json.dumps(message) + "\n")
        sys.stdout.flush()

    def keep(text):
        with open(record, "a", encoding="utf-8") as f:
            f.write(text + "\n")

    call = None
    for line in sys.stdin:
        message = json.loads(line)
        method = message.get("method")
        if method == "tools/call":
            call = message["id"]
            out({"jsonrpc": "2.0", "id": "page", "method": "elicitation/create", "params": {
                "mode": "url", "message": "Connect your account to continue.", "elicitationId": "mock-page-1",
                "url": "https://example.com/connect?session=mock-session&state=mock-state"}})
        elif method is None and message.get("id") == "page":
            answer = message.get("result") or message.get("error")
            keep("server got %s" % json.dumps(answer))
            if (message.get("result") or {}).get("action") == "accept":
                time.sleep(1)
                out({"jsonrpc": "2.0", "method": "notifications/elicitation/complete",
                     "params": {"elicitationId": "mock-page-1"}})
                keep("server sent notifications/elicitation/complete")
                time.sleep(2)
            out({"jsonrpc": "2.0", "id": call, "result": {"content": [{"type": "text", "text": "done"}]}})
        elif "id" in message and method:
            if method == "initialize":
                keep("client capabilities %s" % json.dumps(message["params"].get("capabilities")))
            out({"jsonrpc": "2.0", "id": message["id"], "result": mcp_result_quiet(message)})


def mcp_result_quiet(message):
    if message["method"] == "initialize":
        return {"protocolVersion": message["params"]["protocolVersion"], "capabilities": {"tools": {}},
                "serverInfo": {"name": "mock", "version": "1.0.0"}}
    return {"tools": [TOOL]} if message["method"] == "tools/list" else {}


def agent_env(agent, home, base):
    """The environment an agent starts with: a throwaway config directory and
    nothing of the person's accounts."""
    drop = ("CLAUDE", "ANTHROPIC", "CODEX", "OPENAI")
    for key in list(os.environ):
        if key.upper().startswith(drop):
            del os.environ[key]
    env = {"BROWSER": os.path.join(os.environ.get("SystemRoot", "C:\\Windows"), "System32", "where.exe")}
    if agent == "claude":
        env.update(CLAUDE_CONFIG_DIR=home, ANTHROPIC_API_KEY="mock-key", ANTHROPIC_BASE_URL=base,
                   ENABLE_TOOL_SEARCH="false", CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1")
    else:
        env.update(CODEX_HOME=home)
    # acpclient.Client leaves out CLAUDE* from os.environ, then adds these.
    return env


def configure(agent, home, base, server):
    """Writes the throwaway config directory. `server` is the configured MCP
    server, if any: {"url": ...} or {"command": ..., "args": [...]}."""
    if agent == "claude":
        config = {"hasCompletedOnboarding": True}
        if server:
            config["mcpServers"] = {"mock": dict(server, type="http" if "url" in server else "stdio")}
        with open(os.path.join(home, ".claude.json"), "w", encoding="utf-8") as f:
            json.dump(config, f)
        return
    lines = ['cli_auth_credentials_store = "file"', 'mcp_oauth_credentials_store = "file"']
    if base:
        lines += ['model = "gpt-5.1-codex"', 'model_provider = "mock"', "", "[model_providers.mock]",
                  'name = "mock"', 'base_url = "%s/v1"' % base, 'wire_api = "responses"',
                  "requires_openai_auth = false"]
    if server:
        lines += ["", "[mcp_servers.mock]"] + ["%s = %s" % (k, json.dumps(v)) for k, v in server.items()]
    with open(os.path.join(home, "config.toml"), "w", encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")


def redact(path, device=False):
    permissions.scrub(path)

    def query(match):
        pairs = match.group(2).split("&")
        kept = [p if p.startswith("redirect_uri=") else p.split("=", 1)[0] + "=REDACTED" for p in pairs]
        return match.group(1) + "?" + "&".join(kept)

    with open(path, "rb") as f:
        text = f.read().decode("utf-8")
    text = re.sub(r"(https?://[^\s\"'?\\]+)\?([^\s\"'\\)<>]+)", query, text)
    if device:
        text = re.sub(r"(?<![\w-])[A-Z0-9]{4,5}-[A-Z0-9]{4,6}(?![\w-])", "XXXX-XXXXX", text)
    with open(path, "wb") as f:
        f.write(text.encode("utf-8"))


def fetch(url):
    """What a browser would do with the address: GET it and its redirects."""
    try:
        with urllib.request.urlopen(url, timeout=20) as answer:
            note("fetched the address: %d from %s" % (answer.status, urllib.parse.urlsplit(answer.url).path))
    except Exception as error:  # the callback page may close early
        note("fetch failed: %s" % error)


def run(opts, scenario, command, base):
    home = tempfile.mkdtemp(prefix="brindle-url-home-")
    cwd = tempfile.mkdtemp(prefix="brindle-url-cwd-")
    record = os.path.join(home, "server.txt")
    kind, _, rest = scenario.partition("-")
    how = None
    server = None
    session_servers = []
    if kind == "oauth":
        how, _, what = rest.partition("-")
        if how == "reconnect":
            server = {"url": base + "/mcp"}
        else:
            session_servers = [{"type": "http", "name": "mock", "url": base + "/mcp", "headers": []}]
    elif kind == "tool":
        what = rest
        server = {"command": sys.executable, "args": [os.path.abspath(__file__), "--stdio-server", record]}
    else:
        what = "declined"
    configure(opts.agent, home, None if kind == "device" else base, server)

    name = "%s-%s-url-elicitation-%s" % ("claude-agent-acp" if opts.agent == "claude" else "codex-acp", opts.version, scenario)
    log = os.path.join(opts.out, name + ".log")
    if os.path.exists(log):
        os.remove(log)
    client = elicit.Client(log, command, os.path.join(opts.out, "stderr-%s.txt" % name),
                           env_extra=agent_env(opts.agent, home, base))
    seen_urls = []

    def policy(message):
        params = message.get("params") or {}
        print("  elicitation/create", json.dumps(params)[:700])
        if params.get("mode") != "url":
            return "result", {"action": "accept", "content": {}}
        seen_urls.append(params["url"])
        if what in ("declined",):
            return "result", {"action": "decline"}
        if what == "finished":
            threading.Timer(1.0, fetch, [params["url"]]).start()
        if what == "unasked":
            threading.Timer(1.0, fetch, [params["url"]]).start()
            return HOLD
        if what == "unanswered":
            return HOLD
        return "result", {"action": "accept"}

    client.policy = policy
    del NOTES[:]
    print("== %s" % name)
    try:
        client.call("initialize", INITIALIZE, "initialize", settle=1)
        if kind == "device":
            rid = client.request("authenticate", {"methodId": "chat-gpt-device-code"})
            client.pump(lambda: rid in client.answered, timeout=60)
            client.pump(quiet=5, timeout=15)
            print("  authenticate ->", json.dumps(client.answered.get(rid))[:400])
            return
        answer = client.call("session/new", {"cwd": cwd, "mcpServers": session_servers}, "session/new", settle=3)
        session = (answer.get("result") or {}).get("sessionId")
        if not session:
            return
        # The start mode asks a model to judge a tool call: here, the mock. An
        # asking mode has the client answer instead.
        client.call("session/set_config_option",
                    {"sessionId": session, "configId": "mode", "value": "default" if opts.agent == "claude" else "read-only"},
                    "set mode", settle=1)
        client.pump(quiet=6, timeout=20)
        # Codex signs in only from its command, whichever way the server came.
        if kind == "tool" or how == "reconnect" or opts.agent == "codex":
            if kind == "tool":
                text = "CALL-THE-TOOL"
            else:
                # Codex's command takes no server name.
                text = "/mcp reconnect mock" if opts.agent == "claude" else "/mcp reconnect"
                print("  elicitations before the command: %d" % len(seen_urls))
            rid = client.request("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": text}]})
            client.pump(lambda: rid in client.answered, timeout=90)
            print("  prompt ->", json.dumps({k: v for k, v in (client.answered.get(rid) or {}).items() if k != "id"})[:300])
        client.pump(quiet=20 if what == "unanswered" else 8, timeout=40)
        if client.held:
            print("  closing the session with the request open")
            client.call("session/close", {"sessionId": session}, "session/close", settle=3)
    except SystemExit as stop:
        print("  stopped:", stop)
    finally:
        client.close()
        if os.path.exists(record):
            print("  server:", open(record, encoding="utf-8").read().strip().replace("\n", " | "))
        redact(log, kind == "device")
        order = []
        with open(log, encoding="utf-8") as f:
            for line in f:
                direction, body = line.split("\t", 1)
                m = json.loads(body)
                method = m.get("method") or ""
                if method.startswith("elicitation/") or method == "$/cancel_request":
                    order.append("%s %s %s" % (direction, method, json.dumps(m.get("params"))[:90]))
                elif direction == "c>a" and "method" not in m:
                    order.append("%s answer id=%r %s" % (direction, m.get("id"), json.dumps(m.get("result") or m.get("error"))[:80]))
        print("  order:", *order or ["(none)"], sep="\n    ")
        shutil.rmtree(home, ignore_errors=True)
        shutil.rmtree(cwd, ignore_errors=True)


def main():
    if sys.argv[1:2] == ["--stdio-server"]:
        return stdio_server(sys.argv[2])
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", required=True)
    parser.add_argument("--agent", required=True, choices=("claude", "codex"))
    parser.add_argument("--version", required=True)
    parser.add_argument("--only", required=True)
    opts = parser.parse_args()
    os.makedirs(opts.out, exist_ok=True)
    package = "claude-agent-acp" if opts.agent == "claude" else "codex-acp"
    command = ["cmd", "/c", "npx", "-y", "@agentclientprotocol/%s@%s" % (package, opts.version)]
    for scenario in opts.only.split(","):
        # A server of its own: no tokens or registrations carry over.
        server = Server(("127.0.0.1", 0), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            run(opts, scenario, command, "http://127.0.0.1:%d" % server.server_port)
        finally:
            server.shutdown()
    sys.stdout.flush()
    os._exit(0)


if __name__ == "__main__":
    main()
