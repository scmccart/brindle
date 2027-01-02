#!/usr/bin/env python3
"""Captures the permission requests Codex and Claude make for shell commands
and tools, for the permission rules' tests, with no window, behind
scripts/acp-log-wrapper.py, which writes the fixtures' log.

    capture-permissions.py --out DIR --label NAME --mode MODE --topic TOPIC
        [--model ID] [--hide-pwsh] --prompt TEXT -- AGENT [ARGS...]

Writes DIR/NAME-VERSION-TOPIC.log, VERSION from `initialize`: one session in a
throwaway directory, MODE set, one prompt. Every permission request is
answered with its one-time reject option, so nothing runs; other requests get
`-32601`. The throwaway project turns Claude's Remote Control and hooks off.

  --hide-pwsh  leaves out of the started process's PATH every directory that
               holds pwsh.

The log is then scrubbed: the account and usage notices are left out, the
commands list is emptied, `configOptions` is cut to mode and model, and
emails, organizations, the home path and the user name are replaced.

    capture-permissions.py --scrub LOG...

scrubs logs already written.

Printed: each permission request's tool call and options, the commands that
ran without asking, and the reply's end.
"""

import argparse
import json
import os
import re
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402
import capture_shared  # noqa: E402


# Notices about the account, not about a permission.
LEFT_OUT = ("_auth/status_update", "auth/status_update", "quota/status_update")


def trim(value):
    """Empties the commands lists and cuts `configOptions` to mode and model."""
    if isinstance(value, dict):
        for key, inner in value.items():
            if key == "availableCommands":
                value[key] = []
            elif key == "configOptions" and isinstance(inner, list):
                value[key] = [o for o in inner if o.get("id") in ("mode", "model")]
            else:
                trim(inner)
    elif isinstance(value, list):
        for inner in value:
            trim(inner)


def join_split_names(entries, user):
    """A streamed text can split the user name over chunks: such a message's
    text is put whole in its first chunk, the others left empty."""
    chunks = {}
    for entry in entries:
        update = (entry[2].get("params") or {}).get("update") or {}
        if str(update.get("sessionUpdate", "")).endswith("_chunk") and "text" in (update.get("content") or {}):
            chunks.setdefault(update.get("messageId"), []).append((entry, update["content"]))
    for parts in chunks.values():
        whole = "".join(content["text"] for _, content in parts)
        apart = sum(content["text"].lower().count(user.lower()) for _, content in parts)
        if whole.lower().count(user.lower()) > apart:
            for number, (entry, content) in enumerate(parts):
                content["text"] = "" if number else whole
                entry[1] = json.dumps(entry[2], separators=(",", ":"), ensure_ascii=False)


def scrub(path):
    user = os.path.basename(os.path.expanduser("~"))
    entries = []  # [direction, text, message]
    with open(path, "rb") as f:
        for line in f.read().decode("utf-8").split("\n"):
            if not line:
                continue
            direction, text = line.split("\t", 1)
            message = json.loads(text)
            if message.get("method") in LEFT_OUT:
                continue
            before = json.dumps(message)
            trim(message)
            if json.dumps(message) != before:
                text = json.dumps(message, separators=(",", ":"), ensure_ascii=False)
            entries.append([direction, text, message])
    join_split_names(entries, user)
    kept = []
    for direction, text, _ in entries:
        text = re.sub(r"[\w.+-]+@[\w-]+(\.[\w-]+)+'s Organization", "Example Org", text)
        text = re.sub(r"[\w.+-]+@[\w-]+\.(com|net|org|io|dev)\b", "user@example.invalid", text)
        text = re.sub(re.escape(user), "user", text, flags=re.IGNORECASE)
        kept.append(direction + "\t" + text)
    with open(path, "wb") as f:
        f.write(("\n".join(kept) + "\n").encode("utf-8"))


def reject(message):
    if message["method"] != "session/request_permission":
        return None
    params = message.get("params") or {}
    print("PERMISSION", json.dumps(params.get("toolCall")))
    options = params.get("options") or []
    print("  options", [(o.get("optionId"), o.get("kind")) for o in options])
    chosen = next((o for o in options if o.get("kind") == "reject_once"), None)
    if not chosen:
        print("  no reject_once option: answered cancelled")
        return "result", {"outcome": {"outcome": "cancelled"}}
    return "result", {"outcome": {"outcome": "selected", "optionId": chosen["optionId"]}}


def project():
    root = tempfile.mkdtemp(prefix="brindle-rules-")
    files = {
        "src/a.txt": "alpha\nneedle\n",
        ".claude/settings.local.json": json.dumps({"remoteControlAtStartup": False, "disableAllHooks": True}),
    }
    for name, text in files.items():
        path = os.path.join(root, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
    acpclient.subprocess.run(["git", "init", "-q"], cwd=root, check=True)
    acpclient.subprocess.run(["git", "add", "src"], cwd=root, check=True)
    acpclient.subprocess.run(
        ["git", "-c", "user.name=Example User", "-c", "user.email=user@example.invalid",
         "-c", "core.hooksPath=/dev/null", "commit", "-qm", "files"],
        cwd=root, check=True,
    )
    return root


def main():
    if sys.argv[1:2] == ["--scrub"]:
        for path in sys.argv[2:]:
            scrub(path)
        return
    parser = argparse.ArgumentParser()
    for name in ("--out", "--label", "--mode", "--topic", "--prompt"):
        parser.add_argument(name, required=True)
    parser.add_argument("--model")
    parser.add_argument("--hide-pwsh", action="store_true")
    parser.add_argument("agent", nargs="+")
    args = parser.parse_args()
    os.makedirs(args.out, exist_ok=True)
    root = project()
    env = {}
    if "claude" in args.label:
        env["CLAUDE_CODE_USE_POWERSHELL_TOOL"] = "1"
    if args.hide_pwsh:
        kept = [d for d in os.environ["PATH"].split(os.pathsep)
                if d and not any(os.path.exists(os.path.join(d, n)) for n in ("pwsh.exe", "pwsh.cmd", "pwsh.bat"))]
        os.environ["PATH"] = os.pathsep.join(kept)
        print("PATH holds pwsh:", acpclient.subprocess.run(["where", "pwsh"], capture_output=True).returncode == 0)

    pending = os.path.join(args.out, "pending-%s-%s.log" % (args.label, args.topic))
    if os.path.exists(pending):
        os.remove(pending)
    client = acpclient.Client(
        pending, args.agent, os.path.join(args.out, "stderr-%s-%s.txt" % (args.label, args.topic)),
        env_extra=env, on_request=reject,
    )
    version = "unknown"
    try:
        answer = client.call("initialize", capture_shared.INITIALIZE, "initialize", settle=1)
        version = answer["result"]["agentInfo"]["version"]
        answer = client.call("session/new", {"cwd": root, "mcpServers": []}, "session/new", settle=3)
        session = answer["result"]["sessionId"]
        for config, value in (("mode", args.mode), ("model", args.model)):
            if value:
                client.call("session/set_config_option", {"sessionId": session, "configId": config, "value": value}, "set " + config)
        client.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": args.prompt}]},
                    "session/prompt", settle=3, timeout=180)
    finally:
        client.close()
        final = os.path.join(args.out, "%s-%s-%s.log" % (args.label, version, args.topic))
        if os.path.exists(pending):
            os.replace(pending, final)
            scrub(final)
            print("log:", final)
    for update in client.updates:
        if update.get("sessionUpdate") in ("tool_call", "tool_call_update"):
            print("UPDATE", json.dumps({k: update.get(k) for k in ("sessionUpdate", "title", "status", "rawInput")})[:400])
    print("REPLY", "".join(u.get("content", {}).get("text", "") for u in client.updates
                           if u.get("sessionUpdate") == "agent_message_chunk")[-500:])
    print("files in src:", sorted(os.listdir(os.path.join(root, "src"))))


if __name__ == "__main__":
    main()
