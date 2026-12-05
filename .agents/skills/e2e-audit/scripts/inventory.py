#!/usr/bin/env python3
"""Lists every e2e case with where it lives, a hash of its body, and its batch.

Output (TSV): case, file, fn, lines, hash, batch, platform
Run from the repository root: python3 -I .agents/skills/e2e-audit/scripts/inventory.py

The hash covers the case function's text and that of the functions in the same
file it reaches (`lines` counts both). A case whose hash matches its ledger
entry hasn't changed, so its verdict is kept without being judged again. A
case listed for both platforms is one row, platform `both`.
"""
import hashlib
import os
import re
import sys

CASES = "tests/e2e/cases"

# Fixed batches, so every audit splits the suite the same way. A file not
# named here goes in "misc".
BATCHES = {
    "agent": ["agent"],
    "agent-features": ["agent_options", "agent_plans", "conversations", "attach", "images", "mixed"],
    "chrome": ["settings", "fonts", "clipboard", "palette", "input", "profile_menu", "tab_menu",
               "zone_menu", "tabs", "zones", "cards"],
    "server": ["local_server", "remote", "instance", "restore", "multi_window"],
    "terminal": ["notify", "dump", "shell", "links", "search", "pointer", "colors", "context",
                 "progress", "status", "reload", "cli", "launch", "commands"],
    "windows": ["win"],
}
BATCH_OF = {module: batch for batch, modules in BATCHES.items() for module in modules}

ENTRY = re.compile(
    r'(?:\bdisplay|\bneeding|Case::headless|Case::display|Case::needing)\(\s*"([^"]+)"\s*,\s*'
    r'(?:&\[[^\]]*\]\s*,\s*)?((?:\w+::)*\w+)\s*,?\s*\)'
)


def body(text, fn):
    """The text of `fn`, from its `fn` keyword to its closing brace."""
    m = re.search(r'^\s*(?:pub(?:\([a-z]+\))?\s+)?fn\s+' + re.escape(fn) + r'\s*[(<]', text, re.M)
    if not m:
        return None
    start = m.start()
    i = text.index("{", m.end())
    depth = 0
    while i < len(text):
        c = text[i]
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return text[start:i + 1]
        i += 1
    return None


def with_helpers(text, fn):
    """`fn`'s text, then the text of every fn in the same file it reaches,
    in name order: a case that only calls a helper changes when the helper does."""
    first = body(text, fn)
    if first is None:
        return None, None
    defined = set(re.findall(r'^\s*(?:pub(?:\([a-z]+\))?\s+)?fn\s+(\w+)', text, re.M))
    seen, queue, parts = {fn}, [first], {}
    while queue:
        for name in re.findall(r'\b(\w+)\s*[(,)]', queue.pop()):
            if name in defined and name not in seen:
                seen.add(name)
                helper = body(text, name)
                if helper:
                    parts[name] = helper
                    queue.append(helper)
    return first, first + "".join(parts[k] for k in sorted(parts))


def entries(list_file, default_module):
    text = open(os.path.join(CASES, list_file + ".rs"), encoding="utf-8").read()
    for name, path in ENTRY.findall(text):
        parts = [p for p in path.split("::") if p != "super"]
        yield name, (parts[-2] if len(parts) > 1 else default_module), parts[-1]


def main():
    sources = {}
    rows, missing = {}, []
    for list_file, default, platform in (("mod", "mod", "unix"), ("win", "win", "windows")):
        for name, module, fn in entries(list_file, default):
            if name in rows:
                # Listed for both platforms: one case, one entry.
                rows[name][6] = "both"
                continue
            if module not in sources:
                path = os.path.join(CASES, module + ".rs")
                sources[module] = open(path, encoding="utf-8").read() if os.path.exists(path) else ""
            own, hashed = with_helpers(sources[module], fn)
            if own is None:
                missing.append(f"{name}: no fn {fn} in {module}.rs")
                continue
            digest = hashlib.sha256(hashed.encode()).hexdigest()[:12]
            rows[name] = [name, f"{CASES}/{module}.rs", fn, str(hashed.count("\n") + 1), digest,
                          BATCH_OF.get(module, "misc"), platform]
    print("case\tfile\tfn\tlines\thash\tbatch\tplatform")
    for row in rows.values():
        print("\t".join(row))
    for line in missing:
        print("inventory: " + line, file=sys.stderr)
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
