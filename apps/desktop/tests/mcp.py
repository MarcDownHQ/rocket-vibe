"""Run through scripts/mcp-smoke.sh in a disposable, offline container."""

import json
import os
import subprocess
import threading
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

binary = "/bin-under-test/rocket-vibe-gtk"
stamp = "2026-10-01T10:00:00.000Z"
rooms = [
    dict(_id="r1", name="general", t="c", _updatedAt=stamp),
    dict(_id="r2", name="locked", t="p", encrypted=True, _updatedAt=stamp),
]
subscriptions = [dict(room, rid=room["_id"], _id="s" + room["_id"], open=True) for room in rooms]
message = dict(_id="m1", rid="r1", msg="test line\n二", u=dict(_id="u2", username="bob"), ts=stamp, _updatedAt=stamp)
sent = []
posted = threading.Event()
writes = []


class Chat(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, **fields):
        data = json.dumps(dict(success=True, **fields)).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        path = self.path.split("?")[0]
        if path.endswith("rooms.get"):
            self.reply(update=rooms, remove=[])
        elif path.endswith("subscriptions.get"):
            self.reply(update=subscriptions, remove=[])
        elif path.endswith("channels.history"):
            self.reply(messages=[message])
        elif path.endswith("chat.search"):
            self.reply(messages=[message, dict(message, rid="r2", msg="unrelated")])
        else:
            self.reply()

    def do_POST(self):
        writes.append(self.path)
        if self.path.endswith("chat.sendMessage"):
            item = json.loads(self.rfile.read(int(self.headers["Content-Length"])))["message"]
            sent.append(item)
            self.reply(message=dict(message, **item))
            posted.set()
        else:
            self.reply()


@contextmanager
def client(*args):
    with subprocess.Popen([binary, "--mcp", *args], stdin=-1, stdout=-1, text=True) as app:
        def request(method, params=None, notify=False):
            data = dict(jsonrpc="2.0", method=method, params=params or {})
            if not notify:
                data["id"] = method
            print(json.dumps(data), file=app.stdin, flush=True)
            if not notify:
                line = app.stdout.readline()
                assert token not in line
                reply = json.loads(line)
                assert reply["id"] == method
                return reply

        request("initialize", dict(protocolVersion="2025-11-25", capabilities={}, clientInfo=dict(name="test", version="1")))
        request("notifications/initialized", notify=True)

        def call(name, expect_error=False, **args):
            response = request("tools/call", dict(name=name, arguments=args))
            if "error" in response:
                assert expect_error, response
                return
            result = response["result"]
            assert result["isError"] == expect_error, result
            if not expect_error:
                return json.loads(result["content"][0]["text"])

        yield call
        app.stdin.close()
        assert app.wait(timeout=6) == 0
        assert app.stdout.read() == ""


assert os.environ["HOME"] == "/tmp/user" and not os.getenv("DISPLAY")
server = ThreadingHTTPServer(("127.0.0.1", 0), Chat)
threading.Thread(target=server.serve_forever, daemon=True).start()
url = f"http://127.0.0.1:{server.server_port}"
token = os.urandom(16).hex()
secret = dict(baseUrl=url, authToken=token, userId="u1", username="alice")
subprocess.run(
    ["secret-tool", "store", "--label=mcp-test", "application", "me.barrut.RocketVibe",
     "kind", "session", "account", url + "|u1"],
    input=json.dumps(secret), text=True, check=True,
)
with client() as call:
    account = call("list_accounts")["accounts"][0]["id"]
    target = dict(account=account, room="r1")
    call("send_message", expect_error=True, text="disabled", **target)
    assert call("list_rooms", account=account, query="GENERAL")["rooms"][0]["id"] == "r1"
    assert call("read_messages", **target)["messages"][0]["text"] == message["msg"]
    hits = call("search_messages", query="test", **target)["messages"]
    assert [m["text"] for m in hits] == [message["msg"]]
    call("read_messages", expect_error=True, account=account, room="r2")
    with client() as second:
        second("list_rooms", expect_error=True, account=account)
    assert not writes, writes
with client("--account", "0" * 32) as call:
    assert not call("list_accounts")["accounts"]
    call("list_rooms", expect_error=True, account=account)
with client("--allow-send", "--account", account) as call:
    call("send_message", expect_error=True, account=account, room="missing", text="invalid")
    call("send_message", expect_error=True, account=account, room="r2", text="locked")
    result = call("send_message", text="hello", **target)
    assert result["status"] == "submitted" and posted.wait(5)
    assert [(m["rid"], m["msg"], m["_id"]) for m in sent] == [("r1", "hello", result["localId"])]
server.shutdown()
print("Headless MCP smoke passed")
