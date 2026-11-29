#!/usr/bin/env python3
"""Captures whether an agent sends plans (OpenSpec change `agents-plans`),
with no window.

    capture-plan.py --out DIR --name NAME [--plan] [--prompt TEXT] -- AGENT [ARGS...]

A scratch project (calc.py with two wrong functions, test_calc.py) is
made, and the agent is asked to read it, fix the two functions and run the
tests. Every permission is allowed. With --plan, `initialize` advertises
`clientCapabilities.plan: {}`. The log is DIR/NAME.log; the update kinds are
counted and every plan-looking update is printed whole.
"""

import json
import os
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import acpclient  # noqa: E402

CALC = '''def add(a, b):
    return a - b


def mul(a, b):
    return a + b
'''
TESTS = '''import unittest

from calc import add, mul


class Calc(unittest.TestCase):
    def test_add(self):
        self.assertEqual(add(2, 3), 5)

    def test_mul(self):
        self.assertEqual(mul(2, 3), 6)


if __name__ == "__main__":
    unittest.main()
'''
PROMPT = (
    "Work in three steps, and plan them first: read calc.py and test_calc.py, fix the two broken "
    "functions in calc.py, then run `python -m unittest` and tell me the result."
)


def allow(message):
    if message["method"] != "session/request_permission":
        return None
    options = (message.get("params") or {}).get("options") or []
    pick = next((o for o in options if "allow" in str(o.get("kind", o.get("optionId", ""))).lower()), None)
    pick = pick or (options[0] if options else None)
    if pick is None:
        return ("result", {"outcome": {"outcome": "cancelled"}})
    return ("result", {"outcome": {"outcome": "selected", "optionId": pick.get("optionId")}})


def main():
    args = sys.argv[1:]
    if "--" not in args:
        sys.exit(__doc__)
    split = args.index("--")
    opts, agent = args[:split], args[split + 1 :]
    out = opts[opts.index("--out") + 1]
    name = opts[opts.index("--name") + 1]
    advertise = "--plan" in opts
    prompt = opts[opts.index("--prompt") + 1] if "--prompt" in opts else PROMPT
    os.makedirs(out, exist_ok=True)
    log = os.path.join(out, name + ".log")
    if os.path.exists(log):
        os.remove(log)
    cwd = tempfile.mkdtemp(prefix="brindle-capture-")
    open(os.path.join(cwd, "calc.py"), "w").write(CALC)
    open(os.path.join(cwd, "test_calc.py"), "w").write(TESTS)
    client = acpclient.Client(log, agent, os.path.join(out, "agent-stderr-%s.txt" % name), on_request=allow)
    init = dict(acpclient.INITIALIZE)
    if advertise:
        init["clientCapabilities"] = dict(init["clientCapabilities"], plan={})
    answer = client.call("initialize", init)
    print("agent:", (answer.get("result") or {}).get("agentInfo"), "advertising plan" if advertise else "today's initialize")
    new = client.call("session/new", {"cwd": cwd, "mcpServers": []})
    session = (new.get("result") or {}).get("sessionId")
    if not session:
        acpclient.stop(client.child)
        sys.exit("session/new failed")
    client.call("session/prompt", {"sessionId": session, "prompt": [{"type": "text", "text": prompt}]}, "session/prompt", settle=4, timeout=420)
    kinds = {}
    for update in client.updates:
        kind = update.get("sessionUpdate")
        kinds[kind] = kinds.get(kind, 0) + 1
        if "plan" in str(kind).lower() or "plan" in json.dumps(update.get("_meta") or {}).lower() and kind not in ("tool_call", "tool_call_update", "agent_message_chunk"):
            print("  PLAN-LIKE:", json.dumps(update)[:900])
    print("  update kinds:", kinds)
    client.close()
    print("log:", log)


if __name__ == "__main__":
    main()
