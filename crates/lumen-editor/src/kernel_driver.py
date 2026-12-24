"""Run notebook cells on a Jupyter kernel for Lumen.

One JSON request per line on stdin: {"id": n, "code": "..."}. One JSON reply per line on
stdout, with nbformat outputs. The kernel keeps its state between requests and stops when
stdin closes.
"""

import json
import sys

# Characters of text one cell keeps, and bytes one reply may take. Lumen drops a longer reply line.
LIMIT = 1_000_000
REPLY_LIMIT = 6_000_000
CUT = "\n[output cut: too large]\n"


def clip(text):
    return text if len(text) <= LIMIT else text[:LIMIT] + CUT


def say(message):
    sys.stdout.write(json.dumps(message) + "\n")
    sys.stdout.flush()


try:
    from jupyter_client.manager import start_new_kernel
except ImportError:
    say({"fatal": "jupyter_client"})
    sys.exit(3)

try:
    manager, client = start_new_kernel(kernel_name=sys.argv[1], startup_timeout=60)
except Exception as error:  # the kernel may be missing or fail in any way
    say({"fatal": str(error)})
    sys.exit(4)


def run(code):
    outputs = []
    size = [0]
    data_size = [0]

    def hook(message):
        kind = message["msg_type"]
        content = message["content"]
        if kind == "clear_output":
            outputs.clear()
            size[0] = 0
            data_size[0] = 0
            return
        if size[0] > LIMIT:
            return
        if kind == "stream":
            text = content["text"]
            room = LIMIT - size[0]
            size[0] += len(text)
            if len(text) > room:
                text = text[:room] + CUT
            last = outputs[-1] if outputs else None
            if last and last["output_type"] == "stream" and last["name"] == content["name"]:
                last["text"] += text
            else:
                outputs.append(
                    {"output_type": kind, "name": content["name"], "text": text}
                )
        elif kind in ("display_data", "execute_result"):
            item = {
                "output_type": kind,
                "data": content["data"],
                "metadata": content.get("metadata", {}),
            }
            if kind == "execute_result":
                item["execution_count"] = content.get("execution_count")
            data_size[0] += len(json.dumps(item))
            if data_size[0] > REPLY_LIMIT:
                # A cut picture or table would be unreadable: say so instead.
                item["data"] = {"text/plain": CUT.strip()}
                item["metadata"] = {}
            size[0] += sum(len(str(value)) for value in item["data"].values()) // 8
            outputs.append(item)
        elif kind == "error":
            outputs.append(
                {
                    "output_type": kind,
                    "ename": clip(content["ename"]),
                    "evalue": clip(content["evalue"]),
                    "traceback": clip("\n".join(content["traceback"])).split("\n"),
                }
            )

    reply = client.execute_interactive(code, output_hook=hook, timeout=None, allow_stdin=False)
    return outputs, reply["content"].get("execution_count")


try:
    for line in sys.stdin:
        request = json.loads(line)
        try:
            outputs, count = run(request["code"])
        except Exception as error:  # report the failure on the cell
            outputs, count = [
                {
                    "output_type": "error",
                    "ename": type(error).__name__,
                    "evalue": clip(str(error)),
                    "traceback": [],
                }
            ], None
        reply = {"id": request["id"], "outputs": outputs, "execution_count": count}
        if len(json.dumps(reply)) > REPLY_LIMIT + LIMIT:
            reply["outputs"] = [{"output_type": "stream", "name": "stderr", "text": CUT}]
        say(reply)
finally:
    client.stop_channels()
    manager.shutdown_kernel(now=True)
