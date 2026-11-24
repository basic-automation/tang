"""Minimal stdio MCP client for figcraft-cli. Usage: fc.py calls.json  (list of [tool, args]) or fc.py --list"""
import json, subprocess, sys

CMD = ["flatpak", "run", "--command=figcraft-cli", "ai.storyteller.figcraft", "mcp", "--attach", "7979", "--timeout", "300"]
p = subprocess.Popen(CMD, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
n = 0
def rpc(method, params=None, notify=False):
    global n
    msg = {"jsonrpc": "2.0", "method": method}
    if params is not None: msg["params"] = params
    if not notify:
        n += 1; msg["id"] = n
    p.stdin.write(json.dumps(msg) + "\n"); p.stdin.flush()
    if notify: return None
    while True:
        line = p.stdout.readline()
        if not line: raise SystemExit("server closed")
        r = json.loads(line)
        if r.get("id") == n: return r
rpc("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "fc", "version": "0"}})
rpc("notifications/initialized", notify=True)
if sys.argv[1] == "--list":
    for t in rpc("tools/list")["result"]["tools"]:
        print("##", t["name"], "-", t.get("description", "")[:400]); print(json.dumps(t["inputSchema"])[:1500])
else:
    for tool, args in json.load(open(sys.argv[1])):
        r = rpc("tools/call", {"name": tool, "arguments": args})
        res = r.get("result") or r.get("error")
        for c in (res.get("content") or [] if isinstance(res, dict) else []):
            if c["type"] == "text": print(tool, "=>", c["text"][:1500])
            elif c["type"] == "image":
                import base64; fn = sys.argv[2] if len(sys.argv) > 2 else "shot.png"
                open(fn, "wb").write(base64.b64decode(c["data"])); print(tool, "=> image", fn)
        if not isinstance(res, dict) or "content" not in res: print(tool, "=>", json.dumps(res)[:1500])
p.stdin.close(); p.wait(timeout=10)
