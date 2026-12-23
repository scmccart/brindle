#!/usr/bin/env python3
"""Captures `_session/steering` (OpenSpec change
`agents-prompt-ghost-text-send-now`, task 0.1), with no window.

    capture-steering.py --out DIR [claude-turn claude-permission codex copilot]

Nothing is written until the whole run is scrubbed: the messages are held in
memory, the auth status updates are dropped, and account names, addresses
and this machine's user are replaced. A file that still holds one of them is
not written; only "clean" or "not clean" is printed about it. The agents'
standard error is discarded.

Claude runs on Haiku in a throwaway directory with Remote Control off and no
user settings.
"""

import json
import os
import queue
import re
import subprocess
import sys
import tempfile
import threading
import time

from capture_shared import INITIALIZE

VERSIONS = {"claude": "0.119.2", "codex": "2.17.0", "copilot": "1.0.127"}
NAMES = {"claude": "claude-agent-acp", "codex": "codex-acp", "copilot": "copilot"}
PACKAGES = {
    "claude": "@agentclientprotocol/claude-agent-acp",
    "codex": "@agentclientprotocol/codex-acp",
    "copilot": "@github/copilot",
}

WORK = "Run `ping -n 15 127.0.0.1` in your shell tool, wait for it, then reply with the single word DONE."
STEER = "Also end your reply with the word PINEAPPLE."


def secrets_of_this_machine():
    found = {}
    for var in ("USERNAME", "COMPUTERNAME"):
        if os.environ.get(var):
            found[os.environ[var]] = "user" if var == "USERNAME" else "host"
    for key, placeholder in (("user.name", "Example User"), ("user.email", "user@example.invalid")):
        value = subprocess.run(["git", "config", "--get", key], capture_output=True, text=True).stdout.strip()
        if value:
            found[value] = placeholder
            if key == "user.name":
                for part in value.split():
                    if len(part) > 2:
                        found[part] = "Example"
    return found


def learn(value, key, found):
    """The account's names, from an auth status."""
    if isinstance(value, dict):
        for name, inner in value.items():
            learn(inner, name, found)
    elif isinstance(value, list):
        for inner in value:
            learn(inner, key, found)
    elif isinstance(value, str) and len(value) > 2:
        lowered = key.lower()
        if "@" in value:
            found[value] = "user@example.invalid"
        elif "org" in lowered and "type" not in lowered:
            found[value] = "Example Org"
        elif lowered in ("name", "displayname", "username", "login", "accountid", "userid"):
            found[value] = "Example User"


def is_auth_status(message):
    return "auth/status" in str(message.get("method", ""))


def scrub(value, found):
    if isinstance(value, dict):
        if value.get("sessionUpdate") == "available_commands_update":
            return {**value, "availableCommands": []}
        return {
            scrub(name, found): scrub(inner, found)
            for name, inner in value.items()
            if not any(word in name.lower() for word in ("account", "organization", "email"))
        }
    if isinstance(value, list):
        return [scrub(inner, found) for inner in value]
    if isinstance(value, str):
        for secret in sorted(found, key=len, reverse=True):
            value = re.sub(re.escape(secret), lambda _: found[secret], value, flags=re.IGNORECASE)
        return re.sub(r"[\w.+-]+@[\w-]+\.[\w.-]+", "user@example.invalid", value)
    return value


def unclean(text, found):
    """Whether `text` still holds a name, or an `@` that isn't a package's or
    the placeholder's."""
    placeholders = set(found.values())
    for secret in found:
        if secret not in placeholders and secret.lower() in text.lower():
            return True
    rest = text
    for allowed in ("user@example.invalid", "@agentclientprotocol/", "@github/", "@openai/", "@anthropic-ai/"):
        rest = rest.replace(allowed, "")
    return bool(re.search(r"[\w.+-]@[\w-]+\.\w", rest))


class Agent:
    def __init__(self, kind, cwd):
        self.kind = kind
        command = ["cmd", "/c", "npx", "-y", "%s@%s" % (PACKAGES[kind], VERSIONS[kind])]
        if kind == "copilot":
            command += ["--acp", "--model", "auto"]
        env = {k: v for k, v in os.environ.items() if not k.upper().startswith("CLAUDE")}
        self.child = subprocess.Popen(
            command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env, cwd=cwd,
            bufsize=0, creationflags=subprocess.CREATE_NO_WINDOW,
        )
        self.lines = []  # (direction, message), in memory only
        self.inbox = queue.Queue()
        self.next_id = 0
        self.hold = False
        self.held = None
        self.answers = {}
        self.updates = []
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in iter(self.child.stdout.readline, b""):
            try:
                self.inbox.put(json.loads(line))
            except ValueError:
                pass
        self.inbox.put(None)

    def _send(self, message):
        self.lines.append(("c>a", message))
        self.child.stdin.write(json.dumps(message).encode() + b"\n")

    def send(self, method, params):
        self.next_id += 1
        self._send({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params})
        return self.next_id

    def allow(self, message):
        options = message["params"].get("options") or []
        chosen = next((o for o in options if o.get("kind") == "allow_once"), options[0])
        self._send({"jsonrpc": "2.0", "id": message["id"],
                    "result": {"outcome": {"outcome": "selected", "optionId": chosen["optionId"]}}})

    def pump(self, until, timeout=180):
        """Handles messages until `until()` holds; False on timeout."""
        deadline = time.time() + timeout
        while not until():
            if time.time() > deadline:
                return False
            try:
                message = self.inbox.get(timeout=0.2)
            except queue.Empty:
                continue
            if message is None:
                raise RuntimeError("the agent closed its output")
            self.lines.append(("a>c", message))
            if "method" in message and "id" in message:
                if message["method"] == "session/request_permission":
                    if self.hold:
                        self.held = message
                    else:
                        self.allow(message)
                else:
                    self._send({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32601, "message": "not here"}})
            elif message.get("method") == "session/update":
                self.updates.append(message["params"].get("update") or {})
            elif "method" not in message:
                self.answers[message.get("id")] = message
        return True

    def quiet(self, seconds):
        end = time.time() + seconds
        self.pump(lambda: time.time() >= end)

    def call(self, method, params, timeout=240):
        request = self.send(method, params)
        if not self.pump(lambda: request in self.answers, timeout):
            raise RuntimeError("%s timed out" % method)
        answer = self.answers[request]
        if "error" in answer:
            raise RuntimeError("%s refused, code %s" % (method, answer["error"].get("code")))
        return answer["result"]

    def stop(self):
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(self.child.pid)], capture_output=True)


def pick(agent, session, options, config, wanted):
    """Sets `config` to the first of its values holding one of `wanted`."""
    for option in options:
        if option.get("id") != config:
            continue
        values = []
        for entry in option.get("options") or []:
            values += [e["value"] for e in entry["options"]] if "options" in entry else [entry["value"]]
        for word in wanted:
            for value in values:
                if word in value.lower():
                    agent.call("session/set_config_option", {"sessionId": session, "configId": config, "value": value})
                    print("  %s=%s" % (config, value))
                    return
    print("  %s not set" % config)


def open_session(agent, cwd):
    initialized = agent.call("initialize", INITIALIZE)
    print("  steering advertised: %s" % json.dumps((initialized.get("_meta") or {}).get("steering")
                                                   or (initialized.get("agentCapabilities", {}).get("_meta") or {}).get("steering")))
    params = {"cwd": cwd, "mcpServers": []}
    if agent.kind == "claude":
        params["_meta"] = {"claudeCode": {"options": {"model": "haiku", "settingSources": ["project", "local"]}}}
    new = agent.call("session/new", params)
    session, options = new["sessionId"], new.get("configOptions") or []
    if agent.kind == "claude":
        pick(agent, session, options, "model", ["haiku"])
        pick(agent, session, options, "mode", ["default"])
    elif agent.kind == "codex":
        pick(agent, session, options, "model", ["mini", "spark"])
        pick(agent, session, options, "reasoning_effort", ["low"])
    else:
        pick(agent, session, options, "model", ["haiku", "mini"])
    return session


def steer(agent, session, label):
    request = agent.send("_session/steering", {
        "sessionId": session,
        "prompt": [{"type": "text", "text": STEER}],
        "_meta": {"steering": {"idleBehavior": "promptRequired"}},
    })
    answered = agent.pump(lambda: request in agent.answers, 20)
    answer = agent.answers.get(request, {})
    shown = {"result": answer["result"]} if "result" in answer else {"error code": (answer.get("error") or {}).get("code")}
    print("  steer %s -> %s" % (label, json.dumps(shown)[:200] if answered else "no answer in 20 s"))
    return request


def prompt(agent, session, text):
    return agent.send("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": text}]})


def finish(agent, turn, steering):
    agent.pump(lambda: turn in agent.answers, 240)
    agent.pump(lambda: steering in agent.answers, 30)
    agent.quiet(3)
    print("  turn ended: %s" % (agent.answers.get(turn, {}).get("result") or {}).get("stopReason"))


def tool_running(agent):
    return lambda: any(u.get("sessionUpdate") == "tool_call" for u in agent.updates)


def claude_turn(agent, session):
    turn = prompt(agent, session, WORK)
    agent.pump(tool_running(agent))
    agent.quiet(3)
    steering = steer(agent, session, "mid-turn")
    finish(agent, turn, steering)
    steer(agent, session, "idle")
    agent.quiet(3)


def claude_permission(agent, session):
    agent.hold = True
    # A command that writes is asked about.
    turn = prompt(agent, session, "Run `ping -n 5 127.0.0.1 > pong.txt` in your shell tool, then reply DONE.")
    agent.pump(lambda: agent.held is not None or turn in agent.answers)
    if agent.held is None:
        print("  no permission asked")
        return
    steering = steer(agent, session, "permission open")
    agent.hold = False
    agent.allow(agent.held)
    finish(agent, turn, steering)


def codex(agent, session):
    turn = prompt(agent, session, WORK)
    agent.pump(tool_running(agent))
    agent.quiet(3)
    steering = steer(agent, session, "mid-turn")
    finish(agent, turn, steering)
    compact = prompt(agent, session, "/compact")
    agent.quiet(0.3)
    steering = steer(agent, session, "compacting")
    print("  compaction still running when answered: %s" % (compact not in agent.answers))
    finish(agent, compact, steering)


def copilot(agent, session):
    turn = prompt(agent, session, WORK)
    agent.pump(tool_running(agent))
    agent.quiet(3)
    steering = steer(agent, session, "mid-turn")
    finish(agent, turn, steering)


SCENARIOS = {
    "claude-turn": ("claude", claude_turn, "steering"),
    "claude-permission": ("claude", claude_permission, "steering-permission"),
    "codex": ("codex", codex, "steering"),
    "copilot": ("copilot", copilot, "steering"),
}


def main():
    args = sys.argv[1:]
    out = args[args.index("--out") + 1]
    wanted = [a for a in args if a in SCENARIOS] or list(SCENARIOS)
    os.makedirs(out, exist_ok=True)
    for name in wanted:
        kind, scenario, suffix = SCENARIOS[name]
        print(name)
        cwd = tempfile.mkdtemp(prefix="steer-")
        os.makedirs(os.path.join(cwd, ".claude"))
        with open(os.path.join(cwd, ".claude", "settings.json"), "w") as settings:
            json.dump({"remoteControlAtStartup": False}, settings)
        agent = Agent(kind, cwd)
        try:
            scenario(agent, open_session(agent, cwd))
        except RuntimeError as error:
            print("  failed: %s" % error)
        finally:
            agent.stop()
        found = secrets_of_this_machine()
        for _, message in agent.lines:
            if is_auth_status(message):
                learn(message.get("params"), "", found)
        text = "".join(
            "%s\t%s\n" % (way, json.dumps(scrub(message, found), separators=(",", ":"), ensure_ascii=False))
            for way, message in agent.lines
            if not is_auth_status(message)
        )
        path = os.path.join(out, "%s-%s-%s.log" % (NAMES[kind], VERSIONS[kind], suffix))
        if unclean(text, found):
            print("  not clean: not written")
            continue
        with open(path, "w", encoding="utf-8", newline="\n") as log:
            log.write(text)
        print("  clean: %s, %d lines" % (os.path.basename(path), text.count("\n")))


if __name__ == "__main__":
    main()
