#!/usr/bin/env python3
"""Job C1: quota/status and quota/status_update on claude-agent-acp and codex-acp.

    capture-quota.py --out DIR NAME -- COMMAND...
Raw traffic (redacted like capture-feedback-batch.py; available_commands_update dropped).
"""
import importlib.util, json, os, sys, time
spec = importlib.util.spec_from_file_location("cfb", os.path.join(os.path.dirname(os.path.abspath(__file__)), "capture-feedback-batch.py"))
cfb = importlib.util.module_from_spec(spec); spec.loader.exec_module(cfb)
a = sys.argv[1:]; out = a[1]; name = a[2]; cmd = a[a.index("--") + 1:]
S = {"agent": name, "steps": []}


def keep(m):
    return not (m.get("method") == "session/update" and m["params"]["update"].get("sessionUpdate") == "available_commands_update")


def dump(c, path):
    with open(path, "w", encoding="utf-8") as f:
        for t, d, m in c.raw:
            if not keep(m):
                continue
            if d == "->" and m.get("method") == "session/prompt":
                m = json.loads(json.dumps(m)); m["params"]["prompt"] = "<prompt>"
            f.write(json.dumps({"t": round(t - c.raw[0][0], 3), "dir": d, "msg": cfb.scrub(m)}) + "\n")


def step(c, label, method, params, **kw):
    t = time.time(); r = c.call(method, params, **kw)
    S["steps"].append({"label": label, "seconds": round(time.time() - t, 2), "answer": cfb.scrub(r)})
    print(label, round(time.time() - t, 2), json.dumps(cfb.scrub(r))[:500])
    return r


c = cfb.Conn(cmd, "C:\\bcap\\A")
try:
    ini = step(c, "initialize", "initialize", cfb.INIT, timeout=120)
    S["quota_capability"] = (ini.get("result") or {}).get("agentCapabilities", {}).get("quota")
    if name == "codex":
        step(c, "quota/status (no session, {})", "quota/status", {}, timeout=60)
        step(c, "quota/status (no session, null params)", "quota/status", None, timeout=60)
    new = step(c, "session/new", "session/new", {"cwd": "C:\\bcap\\A", "mcpServers": []}, timeout=120)
    sid = new["result"]["sessionId"]
    step(c, "quota/status {sessionId}", "quota/status", {"sessionId": sid}, timeout=60)
    step(c, "quota/status {}", "quota/status", {}, timeout=60)
    m = c.mark()
    step(c, "prompt", "session/prompt", {"sessionId": sid, "prompt": [{"type": "text", "text": "Reply with the single word OK."}]}, timeout=300, settle=5)
    step(c, "quota/status after prompt", "quota/status", {"sessionId": sid}, timeout=60)
    time.sleep(3)
finally:
    dump(c, os.path.join(out, "%s-quota.jsonl" % name))
    c.close()
S["updates"] = [cfb.scrub(m) for _, d, m in c.raw if d == "<-" and str(m.get("method", "")).startswith("quota")]
S["other_methods"] = sorted({m.get("method") for _, d, m in c.raw if d == "<-" and m.get("method") and m["method"] != "session/update"})
json.dump(S, open(os.path.join(out, "%s-quota-summary.json" % name), "w", encoding="utf-8"), indent=1)
print("UPDATES", json.dumps(S["updates"])[:3000]); print("OTHER", S["other_methods"], "cap", S["quota_capability"])
