"""A small scripted ACP client for the capture scripts (no window).

It runs an agent behind scripts/acp-log-wrapper.py, which writes the
fixtures' log, and gives `request`/`wait` over it. Messages from the agent
that are requests (permissions, terminals) go to `on_request`, which
answers them; notifications are kept in `updates`.
"""

import json
import os
import queue
import subprocess
import sys
import threading
import time

WRAPPER = os.path.join(os.path.dirname(os.path.abspath(__file__)), "acp-log-wrapper.py")

# What Brindle sends in `initialize`.
INITIALIZE = {
    "protocolVersion": 1,
    "clientCapabilities": {"auth": {"terminal": True}, "session": {"configOptions": {"boolean": {}}}},
    "clientInfo": {"name": "brindle", "version": "0.3.0"},
}


def stop(child):
    """Ends the wrapper and the agent under it."""
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)], capture_output=True)


class Client:
    def __init__(self, log, agent, stderr_path, env_extra=None, on_request=None):
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("CLAUDE")}
        env.update(env_extra or {})
        self.child = subprocess.Popen(
            [sys.executable, WRAPPER, "--log", log, "--"] + agent,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=open(stderr_path, "ab"),
            env=env,
            bufsize=0,
        )
        self.messages = queue.Queue()
        self.updates = []
        self.requests = []  # what the agent asked of the client: (method, params)
        self.on_request = on_request
        self.next_id = 0
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in iter(self.child.stdout.readline, b""):
            try:
                self.messages.put(json.loads(line))
            except ValueError:
                pass
        self.messages.put(None)

    def _send(self, message):
        self.child.stdin.write(json.dumps(message).encode() + b"\n")

    def request(self, method, params):
        self.next_id += 1
        self._send({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params})
        return self.next_id

    def wait(self, request_id, timeout=240, settle=1.5):
        """The answer to `request_id`, after `settle` quiet seconds more."""
        deadline = time.time() + timeout
        answer = None
        quiet_until = None
        while time.time() < deadline:
            try:
                message = self.messages.get(timeout=0.5)
            except queue.Empty:
                if answer is not None and time.time() >= quiet_until:
                    return answer
                continue
            if message is None:
                raise SystemExit("the agent closed its output")
            if "method" in message and "id" in message:
                self.requests.append((message["method"], message.get("params")))
                outcome = self.on_request(message) if self.on_request else None
                key, value = outcome if outcome else ("error", {"code": -32601, "message": "not here"})
                self._send({"jsonrpc": "2.0", "id": message["id"], key: value})
            elif "method" in message:
                if message["method"] == "session/update":
                    self.updates.append((message.get("params") or {}).get("update") or {})
            elif message.get("id") == request_id:
                answer = message
                quiet_until = time.time() + settle
                continue
            if answer is not None:
                quiet_until = time.time() + settle
        raise SystemExit("timed out")

    def call(self, method, params, label=None, settle=1.5, timeout=240):
        answer = self.wait(self.request(method, params), timeout=timeout, settle=settle)
        shown = json.dumps({k: v for k, v in answer.items() if k in ("result", "error")})
        print("%s -> %s" % (label or method, shown[:600]))
        return answer

    def close(self):
        try:
            self.child.stdin.close()
        except OSError:
            pass
        try:
            self.child.wait(timeout=15)
        except subprocess.TimeoutExpired:
            stop(self.child)
