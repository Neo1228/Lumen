#!/usr/bin/env python3
"""A small language server for tests: `stub_server.py LOG_FILE [options]`.

Options: `--encoding utf-8|utf-16|utf-32` (position encoding it offers; default utf-16),
`--sync 1|2` (full or incremental), `--slow SECONDS` (delay hover/completion answers),
`--no-format` (no formatting provider), `--no-decor` (no inlay hints or semantic tokens),
`--index N` (the first N hover / definition / completion requests get what a server still indexing
sends: hover "content modified" (-32801), definition and completion `null`).

It logs every message it receives (one JSON object per line) to LOG_FILE and implements:
diagnostics for the word TODO (warning) and BROKEN (error), hover (`hover:<word>`), definition (the `def <word>` line),
completion (`.` offers push/len; otherwise words with the typed prefix), resolve, rename of a word
and formatting (strip trailing blanks). Text `CRASH` in a document kills the server.

Language features beyond that: references (every whole-word match in the open documents),
implementation (`impl <word>` lines), type definition (`type <word>` lines), signature help
(`name(` before the caret; the active parameter counts commas), document symbols (`def NAME` lines
and `struct NAME` with indented `field NAME` children), workspace symbols (`def NAME` in every
open document), code actions (quick fix per TODO diagnostic, a lazily resolved refactor that
renames a file, one that creates a file and one that runs the command `stub.touch`, which makes the
server send `workspace/applyEdit`).
"""
import json, os, re, sys, time, threading

log = open(sys.argv[1], "a", buffering=1)
opts = sys.argv[2:]
def opt(name, default):
    return opts[opts.index(name) + 1] if name in opts else default
enc = opt("--encoding", "utf-16")
sync = int(opt("--sync", "2"))
slow = float(opt("--slow", "0"))
no_format = "--no-format" in opts
no_decor = "--no-decor" in opts
loading = int(opt("--index", "0"))
docs = {}
lock = threading.Lock()
cancelled = set()

def send(v):
    b = json.dumps(v).encode()
    with lock:
        sys.stdout.buffer.write(b"Content-Length: %d\r\n\r\n" % len(b) + b)
        sys.stdout.buffer.flush()

def read():
    head = b""
    while not head.endswith(b"\r\n\r\n"):
        c = sys.stdin.buffer.read(1)
        if not c:
            sys.exit(0)
        head += c
    n = int([l for l in head.decode().split("\r\n") if l.lower().startswith("content-length")][0].split(":")[1])
    return json.loads(sys.stdin.buffer.read(n))

def units(s):
    if enc == "utf-8": return len(s.encode())
    if enc == "utf-32": return len(s)
    return len(s.encode("utf-16-le")) // 2

def col_to_index(line, col):
    n = 0
    for i, ch in enumerate(line):
        if n >= col: return i
        n += units(ch)
    return len(line)

def split_lines(text):
    """(start offset, content) of every line; \r\n, \r and \n each end one, as LSP says."""
    out, start = [], 0
    for m in re.finditer(r"\r\n|\r|\n", text):
        out.append((start, text[start:m.start()]))
        start = m.end()
    out.append((start, text[start:]))
    return out

def lines_of(text):
    return [line for _, line in split_lines(text)]

def apply_change(text, ch):
    if "range" not in ch: return ch["text"]
    lines = split_lines(text)
    def off(p):
        if p["line"] >= len(lines): return len(text)
        start, line = lines[p["line"]]
        return start + col_to_index(line, p["character"])
    a, b = off(ch["range"]["start"]), off(ch["range"]["end"])
    return text[:a] + ch["text"] + text[b:]

def diagnostics(uri):
    out = []
    for n, line in enumerate(lines_of(docs[uri])):
        for m in re.finditer("TODO", line):
            out.append({"range": {"start": {"line": n, "character": units(line[:m.start()])},
                                  "end": {"line": n, "character": units(line[:m.end()])}},
                        "severity": 2, "source": "stub", "code": "T1", "message": "todo left"})
        for m in re.finditer("BROKEN", line):
            out.append({"range": {"start": {"line": n, "character": units(line[:m.start()])},
                                  "end": {"line": n, "character": units(line[:m.end()])}},
                        "severity": 1, "source": "stub", "code": "E1", "message": "broken here"})
    send({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": {"uri": uri, "diagnostics": out}})

def location(uri, line, start, end):
    return {"uri": uri, "range": {"start": {"line": line, "character": start}, "end": {"line": line, "character": end}}}

def word_at(uri, pos):
    lines = lines_of(docs[uri])
    line = lines[pos["line"]] if pos["line"] < len(lines) else ""
    i = col_to_index(line, pos["character"])
    a = i
    while a > 0 and (line[a-1].isalnum() or line[a-1] == "_"): a -= 1
    b = i
    while b < len(line) and (line[b].isalnum() or line[b] == "_"): b += 1
    return line[a:b], a, b, line

def still_indexing():
    global loading
    if loading > 0:
        loading -= 1
        return True
    return False

def answer_later(msg, result):
    def run():
        time.sleep(slow)
        if msg["id"] in cancelled: return
        send({"jsonrpc": "2.0", "id": msg["id"], "result": result})
    threading.Thread(target=run, daemon=True).start()

while True:
    msg = read()
    log.write(json.dumps(msg) + "\n")
    m = msg.get("method")
    if m == "initialize":
        offered = (msg["params"].get("capabilities", {}).get("general", {}) or {}).get("positionEncodings", [])
        chosen = enc if enc in offered else "utf-16"
        caps = {"positionEncoding": chosen, "textDocumentSync": {"openClose": True, "change": sync, "save": {}},
                "hoverProvider": True, "definitionProvider": True,
                "completionProvider": {"triggerCharacters": ["."], "resolveProvider": True},
                "renameProvider": {"prepareProvider": True},
                "referencesProvider": True, "implementationProvider": True, "typeDefinitionProvider": True,
                "documentSymbolProvider": True, "workspaceSymbolProvider": True,
                "signatureHelpProvider": {"triggerCharacters": ["(", ","], "retriggerCharacters": [")"]},
                "codeActionProvider": {"resolveProvider": True},
                "executeCommandProvider": {"commands": ["stub.touch"]}}
        if not no_format: caps["documentFormattingProvider"] = True
        if not no_decor:
            caps["inlayHintProvider"] = True
            caps["semanticTokensProvider"] = {"full": True, "legend": {
                "tokenTypes": ["keyword", "variable", "number", "string", "function", "type", "comment", "operator"],
                "tokenModifiers": []}}
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"capabilities": caps, "serverInfo": {"name": "stub"}}})
        send({"jsonrpc": "2.0", "id": 9001, "method": "workspace/configuration", "params": {"items": [{}]}})
    elif m == "textDocument/didOpen":
        d = msg["params"]["textDocument"]; docs[d["uri"]] = d["text"]
        if "CRASH" in d["text"]: sys.exit(3)
        diagnostics(d["uri"])
    elif m == "textDocument/didChange":
        p = msg["params"]; uri = p["textDocument"]["uri"]
        for ch in p["contentChanges"]: docs[uri] = apply_change(docs[uri], ch)
        if "CRASH" in docs[uri]: sys.exit(3)
        diagnostics(uri)
    elif m == "$/cancelRequest":
        cancelled.add(msg["params"]["id"])
    elif m == "textDocument/inlayHint":
        uri = msg["params"]["textDocument"]["uri"]; out = []
        for n, line in enumerate(lines_of(docs[uri])):
            for mm in re.finditer(r"\blet (\w+)", line):
                end = mm.end(1)
                out.append({"position": {"line": n, "character": units(line[:end])},
                            "label": ": i32", "paddingLeft": False, "paddingRight": False})
        send({"jsonrpc": "2.0", "id": msg["id"], "result": out})
    elif m == "textDocument/semanticTokens/full":
        uri = msg["params"]["textDocument"]["uri"]; data = []
        prev_line = 0; prev_start = 0
        def line_tokens(line):
            toks = []; i = 0; n = len(line)
            while i < n:
                c = line[i]
                if c.isspace(): i += 1; continue
                if c == "#" or line.startswith("//", i):
                    toks.append((i, n - i, 6)); break
                if c in ("\"", "'"):
                    q = c; j = i + 1
                    while j < n:
                        if line[j] == "\\": j += 2; continue
                        if line[j] == q: j += 1; break
                        j += 1
                    toks.append((i, j - i, 3)); i = j; continue
                if c.isdigit():
                    j = i + 1
                    while j < n and (line[j].isalnum() or line[j] in "._"): j += 1
                    toks.append((i, j - i, 2)); i = j; continue
                if c.isalpha() or c == "_":
                    j = i + 1
                    while j < n and (line[j].isalnum() or line[j] == "_"): j += 1
                    word = line[i:j]
                    if word in ("let", "fn", "def", "struct", "impl", "return", "use", "pub"):
                        toks.append((i, j - i, 0))
                        if word in ("fn", "def", "struct"):
                            k = j
                            while k < n and line[k] == " ": k += 1
                            m2 = k
                            while m2 < n and (line[m2].isalnum() or line[m2] == "_"): m2 += 1
                            if m2 > k:
                                toks.append((k, m2 - k, 4 if word in ("fn", "def") else 5))
                                i = m2; continue
                    else:
                        toks.append((i, j - i, 1))
                    i = j; continue
                if line.startswith("->", i) or c in "=+-*/<>!":
                    ln = 2 if line.startswith("->", i) else 1
                    toks.append((i, ln, 7)); i += ln; continue
                i += 1
            return toks
        for n, line in enumerate(lines_of(docs[uri])):
            for start, length, typ in line_tokens(line):
                u_start = units(line[:start]); u_len = units(line[start:start + length])
                dl = n - prev_line
                ds = u_start if dl > 0 else u_start - prev_start
                data.extend([dl, ds, u_len, typ, 0])
                prev_line = n; prev_start = u_start
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"data": data}})
    elif m == "textDocument/hover":
        uri = msg["params"]["textDocument"]["uri"]; w = word_at(uri, msg["params"]["position"])[0]
        if still_indexing():
            send({"jsonrpc": "2.0", "id": msg["id"], "error": {"code": -32801, "message": "content modified"}})
            continue
        if w == "docs":
            md = "# Title\n\nSome `code` and **bold** [link](http://x).\n\n- first point\n- second point\n\n```rust\nfn shown()\n```"
            answer_later(msg, {"contents": {"kind": "markdown", "value": md}})
            continue
        answer_later(msg, {"contents": {"kind": "markdown", "value": "```\nhover:%s\n```" % w}} if w else None)
    elif m == "textDocument/definition":
        uri = msg["params"]["textDocument"]["uri"]; w = word_at(uri, msg["params"]["position"])[0]
        if still_indexing():
            send({"jsonrpc": "2.0", "id": msg["id"], "result": None})
            continue
        res = None
        for n, line in enumerate(lines_of(docs[uri])):
            i = line.find("def " + w)
            if w and i >= 0:
                res = {"uri": uri, "range": {"start": {"line": n, "character": units(line[:i + 4])},
                                             "end": {"line": n, "character": units(line[:i + 4 + len(w)])}}}
        send({"jsonrpc": "2.0", "id": msg["id"], "result": res})
    elif m == "textDocument/completion":
        if still_indexing():
            answer_later(msg, None)
            continue
        uri = msg["params"]["textDocument"]["uri"]; pos = msg["params"]["position"]
        w, a, b, line = word_at(uri, pos)
        before = line[:col_to_index(line, pos["character"])]
        if before.endswith("."):
            items = [{"label": "push", "kind": 2, "detail": "fn(&mut self, T)", "insertText": "push($0)", "insertTextFormat": 2},
                     {"label": "len", "kind": 2, "detail": "fn(&self) -> usize"}]
        elif w == "snippet":
            items = [{"label": "snippet", "kind": 3, "insertText": "snippet(${1:value}, $0)", "insertTextFormat": 2}]
        else:
            seen = sorted({x for x in re.findall(r"[A-Za-z_]\w*", docs[uri]) if x.startswith(w) and x != w}) if w else []
            items = [{"label": x, "kind": 6, "textEdit": {"range": {"start": {"line": pos["line"], "character": units(line[:a])},
                      "end": {"line": pos["line"], "character": units(line[:b])}}, "newText": x}} for x in seen]
        answer_later(msg, {"isIncomplete": False, "items": items})
    elif m == "completionItem/resolve":
        item = dict(msg["params"]); item["documentation"] = {"kind": "markdown", "value": "docs for " + item["label"]}
        send({"jsonrpc": "2.0", "id": msg["id"], "result": item})
    elif m == "textDocument/prepareRename":
        uri = msg["params"]["textDocument"]["uri"]; w, a, b, line = word_at(uri, msg["params"]["position"])
        pos = msg["params"]["position"]
        send({"jsonrpc": "2.0", "id": msg["id"], "result": ({"range": {"start": {"line": pos["line"], "character": units(line[:a])},
              "end": {"line": pos["line"], "character": units(line[:b])}}, "placeholder": w} if w else None)})
    elif m == "textDocument/rename":
        uri = msg["params"]["textDocument"]["uri"]; w = word_at(uri, msg["params"]["position"])[0]
        edits = []
        for n, line in enumerate(lines_of(docs[uri])):
            for mm in re.finditer(r"\b%s\b" % re.escape(w), line):
                edits.append({"range": {"start": {"line": n, "character": units(line[:mm.start()])},
                                        "end": {"line": n, "character": units(line[:mm.end()])}}, "newText": msg["params"]["newName"]})
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"changes": {uri: edits}}})
    elif m == "textDocument/formatting":
        uri = msg["params"]["textDocument"]["uri"]; edits = []
        for n, line in enumerate(lines_of(docs[uri])):
            if line != line.rstrip():
                edits.append({"range": {"start": {"line": n, "character": units(line.rstrip())},
                                        "end": {"line": n, "character": units(line)}}, "newText": ""})
        send({"jsonrpc": "2.0", "id": msg["id"], "result": edits})
    elif m == "textDocument/references":
        uri = msg["params"]["textDocument"]["uri"]; w = word_at(uri, msg["params"]["position"])[0]
        res = []
        for u, text in docs.items():
            for n, line in enumerate(lines_of(text)):
                for mm in re.finditer(r"\b%s\b" % re.escape(w), line) if w else []:
                    res.append(location(u, n, units(line[:mm.start()]), units(line[:mm.end()])))
        send({"jsonrpc": "2.0", "id": msg["id"], "result": res})
    elif m in ("textDocument/implementation", "textDocument/typeDefinition"):
        uri = msg["params"]["textDocument"]["uri"]; w = word_at(uri, msg["params"]["position"])[0]
        keyword = "impl " if m.endswith("implementation") else "type "
        res = []
        for u, text in docs.items():
            for n, line in enumerate(lines_of(text)):
                i = line.find(keyword + w)
                if w and i >= 0:
                    res.append(location(u, n, units(line[:i + len(keyword)]), units(line[:i + len(keyword) + len(w)])))
        send({"jsonrpc": "2.0", "id": msg["id"], "result": res})
    elif m == "textDocument/signatureHelp":
        uri = msg["params"]["textDocument"]["uri"]; pos = msg["params"]["position"]
        line = lines_of(docs[uri])[pos["line"]]
        before = line[:col_to_index(line, pos["character"])]
        open_at = before.rfind("(")
        name = re.findall(r"(\w+)$", before[:open_at]) if open_at >= 0 else []
        if not name or ")" in before[open_at:]:
            send({"jsonrpc": "2.0", "id": msg["id"], "result": None})
        else:
            label = "%s(a: i32, b: i32)" % name[0]
            send({"jsonrpc": "2.0", "id": msg["id"], "result": {
                "signatures": [{"label": label, "documentation": {"kind": "markdown", "value": "Adds **two** numbers."},
                                "parameters": [{"label": "a: i32"}, {"label": "b: i32", "documentation": "the second"}]}],
                "activeSignature": 0, "activeParameter": before[open_at:].count(",")}})
    elif m == "textDocument/documentSymbol":
        uri = msg["params"]["textDocument"]["uri"]; out = []
        def sym(name, kind, n, col, children=None):
            r = {"start": {"line": n, "character": col}, "end": {"line": n, "character": col + len(name)}}
            d = {"name": name, "kind": kind, "range": r, "selectionRange": r}
            if children is not None: d["children"] = children
            return d
        for n, line in enumerate(lines_of(docs[uri])):
            mm = re.match(r"def (\w+)", line)
            if mm: out.append(sym(mm.group(1), 12, n, 4))
            mm = re.match(r"struct (\w+)", line)
            if mm: out.append(sym(mm.group(1), 23, n, 7, []))
            mm = re.match(r"\s+field (\w+)", line)
            if mm and out and "children" in out[-1]: out[-1]["children"].append(sym(mm.group(1), 8, n, line.index("field ") + 6))
        send({"jsonrpc": "2.0", "id": msg["id"], "result": out})
    elif m == "workspace/symbol":
        q = msg["params"]["query"].lower(); out = []
        for u, text in docs.items():
            for n, line in enumerate(lines_of(text)):
                mm = re.match(r"def (\w+)", line)
                if mm and q in mm.group(1).lower():
                    out.append({"name": mm.group(1), "kind": 12, "containerName": "stub",
                                "location": location(u, n, 4, 4 + len(mm.group(1)))})
        send({"jsonrpc": "2.0", "id": msg["id"], "result": out})
    elif m == "textDocument/codeAction":
        uri = msg["params"]["textDocument"]["uri"]; out = []
        for d in msg["params"]["context"]["diagnostics"]:
            if d.get("code") == "T1":
                out.append({"title": "Remove TODO", "kind": "quickfix", "isPreferred": True, "diagnostics": [d],
                            "edit": {"documentChanges": [{"textDocument": {"uri": uri, "version": None},
                                                          "edits": [{"range": d["range"], "newText": ""}]}]}})
        out.append({"title": "Move to moved.txt", "kind": "refactor", "data": {"uri": uri}})
        out.append({"title": "Create made.txt", "kind": "refactor.extract",
                    "edit": {"documentChanges": [{"kind": "create", "uri": uri.rsplit("/", 1)[0] + "/made.txt"},
                                                 {"textDocument": {"uri": uri.rsplit("/", 1)[0] + "/made.txt", "version": None},
                                                  "edits": [{"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}}, "newText": "made\n"}]}]}})
        out.append({"title": "Touch", "kind": "source", "command": {"title": "Touch", "command": "stub.touch", "arguments": [uri]}})
        send({"jsonrpc": "2.0", "id": msg["id"], "result": out})
    elif m == "codeAction/resolve":
        item = dict(msg["params"]); uri = item["data"]["uri"]
        item["edit"] = {"documentChanges": [{"kind": "rename", "oldUri": uri, "newUri": uri.rsplit("/", 1)[0] + "/moved.txt"}]}
        send({"jsonrpc": "2.0", "id": msg["id"], "result": item})
    elif m == "workspace/executeCommand":
        uri = msg["params"]["arguments"][0]
        send({"jsonrpc": "2.0", "id": 9100, "method": "workspace/applyEdit", "params": {"label": "Touch",
              "edit": {"changes": {uri: [{"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}}, "newText": "// touched\n"}]}}}})
        send({"jsonrpc": "2.0", "id": msg["id"], "result": None})
    elif m == "shutdown":
        send({"jsonrpc": "2.0", "id": msg["id"], "result": None})
    elif m == "exit":
        sys.exit(0)
    elif "id" in msg and m:
        send({"jsonrpc": "2.0", "id": msg["id"], "error": {"code": -32601, "message": "nope"}})
