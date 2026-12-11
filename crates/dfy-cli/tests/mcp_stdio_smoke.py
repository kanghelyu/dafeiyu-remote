#!/usr/bin/env python3
"""Offline real-pipe smoke test for the packaged `dfy mcp serve` command."""
import json
import queue
import subprocess
import sys
import threading

PROTOCOL = "2025-11-25"
# 从工作区 Cargo.toml 读取当前版本，避免每次发版手改断言。
VERSION = "0.0.0"
_toml = __file__.rsplit("/crates/", 1)[0] if "/crates/" in __file__ else "."
try:
    import re
    with open(_toml + "/Cargo.toml", encoding="utf-8") as _fh:
        _m = re.search(r'^version\s*=\s*"([^"]+)"', _fh.read(), re.M)
    if _m:
        VERSION = _m.group(1)
except OSError:
    pass
LIMIT = 16 * 1024
if len(sys.argv) != 2:
    raise SystemExit("usage: mcp_stdio_smoke.py PATH_TO_DFY")


def start(binary):
    proc = subprocess.Popen([binary, "mcp", "serve"], stdin=subprocess.PIPE,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    lines = queue.Queue()
    def pump():
        for line in proc.stdout:
            lines.put(line)
        lines.put(None)
    threading.Thread(target=pump, daemon=True).start()
    proc._mcp_lines = lines
    return proc


def send(proc, method, params, request_id=None, notification=False):
    message = {"jsonrpc": "2.0", "method": method}
    if params is not None:
        message["params"] = params
    if not notification:
        message["id"] = request_id
    proc.stdin.write(json.dumps(message, separators=(",", ":")).encode() + b"\n")
    proc.stdin.flush()
    if notification:
        return None
    line = proc._mcp_lines.get(timeout=8)
    assert line is not None, "unexpected EOF"
    response = json.loads(line)
    assert response.get("id") == request_id, (response, request_id)
    return response


def close_clean(proc):
    try:
        proc.stdin.close()
    except BrokenPipeError:
        pass
    assert proc._mcp_lines.get(timeout=8) is None, "unexpected extra stdout line"
    assert proc.wait(timeout=8) == 0
    stderr = proc.stderr.read()
    assert stderr == b"", stderr.decode(errors="replace")

proc = start(sys.argv[1])
try:
    early = send(proc, "tools/list", None, 1)
    assert early["error"]["code"] == -32000
    init = send(proc, "initialize", {
        "protocolVersion": PROTOCOL,
        "capabilities": {
            "roots": {"listChanged": True}, "sampling": {},
            "experimental": {"private": "SYNTHETIC_EXPERIMENTAL_MARKER"},
        },
        "clientInfo": {"name": "offline-smoke", "title": "SYNTHETIC_CLIENT_TITLE_MARKER", "version": "1"},
    }, 2)
    assert init["result"]["protocolVersion"] == PROTOCOL
    assert init["result"]["serverInfo"]["version"] == VERSION, init["result"]["serverInfo"]
    assert init["result"]["capabilities"] == {"tools": {}}
    assert "SYNTHETIC_CLIENT_TITLE_MARKER" not in json.dumps(init)
    assert "SYNTHETIC_EXPERIMENTAL_MARKER" not in json.dumps(init)
    send(proc, "notifications/initialized", None, notification=True)
    assert send(proc, "ping", None, 3)["result"] == {}
    listed = send(proc, "tools/list", None, 4)["result"]["tools"]
    assert [tool["name"] for tool in listed] == ["get_diagnostics"]
    assert listed[0]["inputSchema"] == {"type": "object", "properties": {}, "additionalProperties": False}
    assert listed[0]["annotations"] == {"readOnlyHint": True, "openWorldHint": False}
    result = send(proc, "tools/call", {"name": "get_diagnostics", "arguments": {}}, 5)
    report = json.loads(result["result"]["content"][0]["text"])
    assert report == {"product": "Dafeiyu", "version": VERSION, "transport": "stdio", "access": "diagnostics_only"}
    assert set(report) == {"product", "version", "transport", "access"}
    secret = "SYNTHETIC_DENY_MARKER"
    for i, method, params in [
        (6, "tools/call", {"name": "get_diagnostics", "arguments": {"path": secret}}),
        (7, "tools/call", {"name": "forward", "arguments": {"token": secret}}),
        (8, "tools/call", {"name": "get_diagnostics", "arguments": {}, "path": secret}),
        (9, "tools/call", {"name": "get_diagnostics", "arguments": {"shell": secret}}),
        (10, "unlisted/network", {"url": secret}),
    ]:
        rejected = send(proc, method, params, i)
        assert "error" in rejected, rejected
        assert secret not in json.dumps(rejected)
    unsupported = send(proc, "initialize", {
        "protocolVersion": "2026-07-28", "capabilities": {},
        "clientInfo": {"name": "offline-smoke", "version": "1"},
    }, 11)
    assert unsupported["error"]["code"] == -32602
    malformed_experimental = send(proc, "initialize", {
        "protocolVersion": PROTOCOL, "capabilities": {"experimental": "not-an-object"},
        "clientInfo": {"name": "offline-smoke", "version": "1"},
    }, 12)
    assert malformed_experimental["error"]["code"] == -32602
    assert "not-an-object" not in json.dumps(malformed_experimental)
    send(proc, "notifications/unknown", {"token": secret}, notification=True)
    proc.stdin.write(b"{broken\n")
    proc.stdin.flush()
    parse_error = json.loads(proc._mcp_lines.get(timeout=8))
    assert parse_error["error"]["code"] == -32700
    close_clean(proc)
finally:
    if proc.poll() is None:
        proc.kill()
        proc.wait()

# Exercise the overlong-frame shutdown through a second real process.
proc = start(sys.argv[1])
try:
    proc.stdin.write(b" " * (LIMIT + 1) + b"\n")
    proc.stdin.flush()
    too_long = json.loads(proc._mcp_lines.get(timeout=8))
    assert too_long["error"]["code"] == -32600
    close_clean(proc)
finally:
    if proc.poll() is None:
        proc.kill()
        proc.wait()
print("PASS: packaged CLI stdio, 2025-11-25 init, fixed tool, negative calls, bounded framing, clean stderr")
