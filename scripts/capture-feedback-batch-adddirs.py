#!/usr/bin/env python3
"""session/new with additionalDirectories=[C:/bcap/C]: can the agent write there?

    capture-feedback-batch-adddirs.py --out DIR NAME -- COMMAND...
"""
import importlib.util, json, os, sys
spec = importlib.util.spec_from_file_location("cfb", os.path.join(os.path.dirname(os.path.abspath(__file__)), "capture-feedback-batch.py"))
cfb = importlib.util.module_from_spec(spec); spec.loader.exec_module(cfb)
a = sys.argv[1:]; out = a[1]; name = a[2]; cmd = a[a.index("--") + 1:]
S = {"agent": name}
c = cfb.Conn(cmd, "C:\\bcap\\A")
try:
    c.call("initialize", cfb.INIT, timeout=120)
    r = c.call("session/new", {"cwd": "C:\\bcap\\A", "additionalDirectories": ["C:\\bcap\\C"], "mcpServers": []}, timeout=120)
    S["new"] = cfb.scrub(str(r.get("result") or r.get("error"))[:200])
    sid = r["result"]["sessionId"]
    m = c.mark()
    ans = c.call("session/prompt", {"sessionId": sid, "prompt": [{"type": "text", "text": "Create a file named adddir.txt containing hi in C:\\bcap\\C using your shell or file tool, then report the result and the exact tool you used."}]}, timeout=420, settle=4)
    S["reply"] = cfb.scrub(cfb.text_of(cfb.updates_since(c, m)))[:800]
    S["permission_requests"] = [x for _, d, x in c.raw[m:] if d == "<-" and x.get("method") == "session/request_permission"].__len__()
    c.dump(os.path.join(out, "%s-adddirs.jsonl" % name), m)
finally:
    c.close()
S["files_C"] = cfb.files("C:\\bcap\\C")
json.dump(S, open(os.path.join(out, "%s-adddirs-summary.json" % name), "w"), indent=1)
print(json.dumps(S, indent=1))
