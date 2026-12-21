#!/usr/bin/env python3
"""Dump one process's AT-SPI tree as tab-separated lines for the Linux runtime check.

Columns: depth, role, accessible id, name, value, focused, showing. Lines are written to
--out; a short summary goes to stdout. The accessible id comes from the AT-SPI
AccessibleId property, which AccessKit fills from each node's author id.
"""

import argparse
import sys

try:
    import pyatspi
except Exception as err:  # noqa: BLE001 - report the import problem to the caller
    sys.stderr.write(f"atspi_tree: cannot import pyatspi: {err}\n")
    sys.exit(3)


def clean(value):
    if value is None:
        return ""
    text = str(value)
    return text.replace("\t", " ").replace("\r", " ").replace("\n", " ").strip()


def accessible_id(acc):
    for name in ("accessibleId", "accessible_id", "get_accessible_id"):
        try:
            attr = getattr(acc, name, None)
            if attr is None:
                continue
            value = attr() if callable(attr) else attr
            if value:
                return clean(value)
        except Exception:  # noqa: BLE001 - optional binding
            pass
    return ""


def text_value(acc):
    try:
        text = acc.queryText()
        return clean(text.getText(0, text.characterCount))
    except Exception:  # noqa: BLE001 - not a text interface
        return ""


def find_app(pid):
    desktop = pyatspi.Registry.getDesktop(0)
    named = None
    for i in range(desktop.childCount):
        try:
            app = desktop.getChildAtIndex(i)
        except Exception:  # noqa: BLE001 - disappearing application
            continue
        if app is None:
            continue
        try:
            if app.get_process_id() == pid:
                return app
        except Exception:  # noqa: BLE001
            pass
        try:
            if named is None and clean(app.name).lower() == "lumen":
                named = app
        except Exception:  # noqa: BLE001
            pass
    return named


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pid", type=int, required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--max-nodes", type=int, default=4000)
    args = parser.parse_args()

    app = find_app(args.pid)
    if app is None:
        sys.stderr.write(f"atspi_tree: no application for pid {args.pid}\n")
        sys.exit(2)

    lines = []
    state = {"nodes": 0}

    def walk(acc, depth):
        if state["nodes"] >= args.max_nodes:
            return
        state["nodes"] += 1
        try:
            role = acc.getRoleName()
        except Exception:  # noqa: BLE001
            role = ""
        try:
            name = clean(acc.name)
        except Exception:  # noqa: BLE001
            name = ""
        try:
            states = acc.getState()
            focused = states.contains(pyatspi.STATE_FOCUSED)
            showing = states.contains(pyatspi.STATE_SHOWING)
        except Exception:  # noqa: BLE001
            focused = False
            showing = False
        value = text_value(acc)
        ident = accessible_id(acc)
        if not value:
            try:
                value = clean(acc.description)
            except Exception:  # noqa: BLE001
                value = ""
        lines.append("\t".join([
            str(depth),
            role,
            ident,
            name,
            value,
            "focused" if focused else "-",
            "showing" if showing else "-",
        ]))
        try:
            count = acc.childCount
        except Exception:  # noqa: BLE001
            count = 0
        for i in range(min(count, 400)):
            try:
                child = acc.getChildAtIndex(i)
            except Exception:  # noqa: BLE001
                continue
            if child is not None:
                walk(child, depth + 1)

    walk(app, 0)
    with open(args.out, "w", encoding="utf-8") as out:
        out.write("\n".join(lines) + ("\n" if lines else ""))
    print(f"atspi_tree: nodes={state['nodes']} app={clean(app.name)}")


if __name__ == "__main__":
    main()
