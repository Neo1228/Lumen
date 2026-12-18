#!/usr/bin/env python3
"""A tiny debug adapter for tests: `stub_adapter.py LOG [--crash-on-continue] [--port N] [--run-in-terminal]`.

`--port N` serves one TCP connection on 127.0.0.1:N instead of stdio. `--run-in-terminal` sends a
`runInTerminal` request after `launch`. `attach` behaves like `launch`.

Debuggee model: the program file's lines. Breakpoints stop on their line; `next` goes one line
down; `stepIn` pushes a frame `inner`; `stepOut` pops it; `continue` runs to the next breakpoint
or terminates. Variables: `x` (int), `obj` (a structure with children a, b), `s` (string).
"""
import json, socket, sys, threading, time

log = open(sys.argv[1], "a", buffering=1)
crash = "--crash-on-continue" in sys.argv
terminal = "--run-in-terminal" in sys.argv
child_session = "--start-debugging" in sys.argv
shift_lines = "--shift-lines" in sys.argv
rfile, wfile = sys.stdin.buffer, sys.stdout.buffer
if "--port" in sys.argv:
    server = socket.socket()
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", int(sys.argv[sys.argv.index("--port") + 1])))
    server.listen(1)
    conn, _ = server.accept()
    rfile, wfile = conn.makefile("rb"), conn.makefile("wb")
seq = [0]
lock = threading.Lock()
state = {"line": 0, "bps": [], "depth": 0, "program": "", "n": 0}

def send(v):
    v["seq"] = seq[0] = seq[0] + 1
    b = json.dumps(v).encode()
    with lock:
        wfile.write(b"Content-Length: %d\r\n\r\n" % len(b) + b)
        wfile.flush()

def read():
    head = b""
    while not head.endswith(b"\r\n\r\n"):
        c = rfile.read(1)
        if not c: sys.exit(0)
        head += c
    n = int([l for l in head.decode().split("\r\n") if l.lower().startswith("content-length")][0].split(":")[1])
    return json.loads(rfile.read(n))

def respond(req, body=None, ok=True, message=""):
    send({"type": "response", "request_seq": req["seq"], "success": ok, "command": req["command"], "body": body or {}, "message": message})

def stopped(reason):
    send({"type": "event", "event": "stopped", "body": {"reason": reason, "threadId": 1, "allThreadsStopped": True}})

def run_to_bp(frm):
    for ln in sorted(state["bps"]):
        if ln > frm:
            state["line"] = ln
            stopped("breakpoint")
            return
    send({"type": "event", "event": "output", "body": {"category": "stdout", "output": "program finished\n"}})
    send({"type": "event", "event": "terminated", "body": {}})

while True:
    req = read()
    log.write(json.dumps(req) + "\n")
    if req.get("type") == "response":
        continue
    c = req.get("command")
    a = req.get("arguments", {})
    if c == "initialize":
        respond(req, {"supportsConfigurationDoneRequest": True, "supportsFunctionBreakpoints": True, "supportsConditionalBreakpoints": True,
                      "exceptionBreakpointFilters": [{"filter": "raised", "label": "Raised"}, {"filter": "uncaught", "label": "Uncaught", "default": True}]})
        send({"type": "event", "event": "initialized"})
    elif c in ("launch", "attach"):
        state["program"] = a.get("program", "")
        respond(req)
        if child_session and a.get("name") != "child":
            send({"type": "request", "command": "startDebugging", "arguments": {"request": "launch", "configuration": {"name": "child", "type": "pwa-node", "program": state["program"]}}})
        if terminal:
            send({"type": "request", "command": "runInTerminal", "arguments": {"kind": "integrated", "title": "stub", "cwd": a.get("cwd", "."), "args": ["echo", "hello world"], "env": {"STUB_ENV": "1"}}})
    elif c == "setFunctionBreakpoints":
        respond(req, {"breakpoints": [{"verified": True} for _ in a.get("breakpoints", [])]})
    elif c == "setExceptionBreakpoints":
        respond(req)
    elif c == "setBreakpoints":
        lines = [b["line"] + (1 if shift_lines else 0) for b in a.get("breakpoints", [])]
        state["bps"] = lines
        respond(req, {"breakpoints": [{"id": l, "verified": l < 100, "line": l} for l in lines]})
    elif c == "configurationDone":
        respond(req)
        send({"type": "event", "event": "output", "body": {"category": "stderr", "output": "warning from stderr\n"}})
        run_to_bp(0)
    elif c == "threads":
        respond(req, {"threads": [{"id": 1, "name": "main"}, {"id": 2, "name": "worker"}]})
    elif c == "stackTrace":
        if a.get("threadId") == 2:
            respond(req, {"stackFrames": [{"id": 3, "name": "worker_loop", "source": {"path": state["program"]}, "line": 1, "column": 1}], "totalFrames": 1})
            continue
        frames = [{"id": 1, "name": "main", "source": {"path": state["program"]}, "line": state["line"], "column": 1}]
        if state["depth"]:
            frames.insert(0, {"id": 2, "name": "inner", "source": {"path": state["program"]}, "line": state["line"], "column": 1})
        respond(req, {"stackFrames": frames, "totalFrames": len(frames)})
    elif c == "scopes":
        respond(req, {"scopes": [{"name": "Locals", "variablesReference": 10, "expensive": False}, {"name": "Globals", "variablesReference": 11, "expensive": True}]})
    elif c == "variables":
        ref = a.get("variablesReference")
        if ref == 10:
            vs = [{"name": "x", "value": str(state["line"]), "type": "int", "variablesReference": 0},
                  {"name": "obj", "value": "Obj{...}", "type": "Obj", "variablesReference": 20},
                  {"name": "s", "value": "'hi'", "type": "str", "variablesReference": 0}]
        elif ref == 20:
            vs = [{"name": "a", "value": "1", "type": "int", "variablesReference": 0}, {"name": "b", "value": "2", "type": "int", "variablesReference": 0}]
        else:
            vs = []
        respond(req, {"variables": vs})
    elif c == "evaluate":
        e = a.get("expression", "")
        if e == "boom":
            respond(req, ok=False, message="name 'boom' is not defined")
        else:
            respond(req, {"result": "%s = %d" % (e, state["line"] * 2), "variablesReference": 0})
    elif c == "continue":
        if crash: sys.exit(5)
        respond(req, {"allThreadsContinued": True})
        send({"type": "event", "event": "continued", "body": {"threadId": 1}})
        run_to_bp(state["line"])
    elif c == "next":
        respond(req); state["line"] += 1; stopped("step")
    elif c == "stepIn":
        respond(req); state["depth"] = 1; stopped("step")
    elif c == "stepOut":
        respond(req); state["depth"] = 0; state["line"] += 1; stopped("step")
    elif c == "pause":
        respond(req); stopped("pause")
    elif c == "disconnect":
        respond(req); sys.exit(0)
    else:
        respond(req, ok=False, message="unsupported: %s" % c)
