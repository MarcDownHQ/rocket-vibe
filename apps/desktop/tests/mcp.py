"""Run through scripts/mcp-smoke.sh in a disposable, offline container."""

import fcntl
import json
import os
import sqlite3
import subprocess
import threading
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlparse

binary = "/bin-under-test/rocket-vibe-gtk"
stamp = "2026-10-01T10:00:00.000Z"
quiet = "2026-09-01T10:00:00.000Z"
rooms = [
    dict(_id="r1", name="general", t="c", lm=stamp, _updatedAt=stamp),
    dict(_id="r2", name="locked", t="p", encrypted=True, lm=stamp, _updatedAt=stamp),
    dict(_id="r3", name="random", t="p", lm=stamp, _updatedAt=stamp),
    dict(_id="r4", name="quiet", t="c", lm=quiet, _updatedAt=quiet),
]
subscriptions = [dict(room, rid=room["_id"], _id="s" + room["_id"], open=True) for room in rooms]
message = dict(_id="m1", rid="r1", msg="test line\n二", u=dict(_id="u2", username="bob"), ts=stamp, _updatedAt=stamp)
twins = [dict(message, _id=f"t{n}", rid="r3", msg=f"twin {n}") for n in range(5)]
reply = dict(message, _id="m2", msg="mine", tmid="m0", u=dict(_id="u1", username="alice"), ts="2026-10-01T11:00:00.000Z")
history = [reply, message, dict(message, _id="m0", msg="earlier", ts="2026-09-30T09:00:00.000Z"), *twins]
refused = set()
asked = []
sent = []
posted = threading.Event()
writes = []


class Chat(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status=200, **fields):
        data = json.dumps(dict(success=status == 200, **fields)).encode()
        self.send_response(status)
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
        elif path.endswith(".history"):
            query = {key: values[0] for key, values in parse_qs(urlparse(self.path).query).items()}
            room, offset = query["roomId"], int(query.get("offset", 0))
            asked.append(room)
            if room in refused:
                return self.reply(403, error="private detail")
            held = [m for m in history if m["rid"] == room and query.get("oldest", "") <= m["ts"] <= query.get("latest", "3")]
            held.sort(key=lambda m: m["ts"], reverse=True)
            self.reply(messages=held[offset:offset + min(2, int(query["count"]))])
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


@contextmanager
def running_app():
    """What a window of the app holds: the shared lock, and its open store, here one no version has migrated yet."""
    profile = Path.home() / ".local/share/rocket-vibe-rs"
    profile.mkdir(parents=True, exist_ok=True)
    path = profile / f"127.0.0.1_{server.server_port}-u1.sqlite"
    with open(profile / "desktop.lock", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_SH)
        store = sqlite3.connect(path, isolation_level=None)
        store.executescript("""
            PRAGMA journal_mode = WAL;
            CREATE TABLE outbox (id TEXT PRIMARY KEY, rid TEXT NOT NULL, text TEXT NOT NULL, thread_id TEXT,
              status TEXT NOT NULL DEFAULT 'pending', attempts INTEGER NOT NULL DEFAULT 0, last_error TEXT,
              created_at INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE messages (id TEXT PRIMARY KEY, rid TEXT NOT NULL, text TEXT, ts INTEGER NOT NULL,
              author_id TEXT NOT NULL, author_name TEXT, system_type TEXT, thread_id TEXT,
              thread_count INTEGER NOT NULL DEFAULT 0, thread_last INTEGER, thread_shown INTEGER NOT NULL DEFAULT 0,
              edited_at INTEGER, attachments TEXT, reactions TEXT, encrypted_raw TEXT, updated_at INTEGER NOT NULL);
            INSERT INTO messages (id, rid, text, ts, author_id, author_name, updated_at)
              VALUES ('w1', 'r1', 'waiting', 1790848000000, 'u1', 'alice', 0);
            INSERT INTO outbox (id, rid, text) VALUES ('w1', 'r1', 'waiting');
        """)

        def state():
            files = {f.name: f.read_bytes() for f in sorted(profile.glob("*")) if not f.name.endswith("-shm")}
            return files, list(store.iterdump()), store.execute("PRAGMA user_version").fetchone()

        before = state()
        yield
        assert state() == before, "a read changed the app's profile"
        store.close()
    for file in profile.glob("*.sqlite*"):
        file.unlink()


def walk(call, **args):
    messages, gaps, cursor = [], [], {}
    for _ in range(50):
        page = call("list_messages", **args, **cursor)
        messages += page["messages"]
        gaps += page["gaps"]
        if page["nextCursor"] is None:
            return messages, gaps, page["complete"]
        assert not page["complete"]
        cursor = dict(cursor=page["nextCursor"])
    raise AssertionError("the walk never ends")


with client() as call:
    account = call("list_accounts")["accounts"][0]["id"]
    target = dict(account=account, room="r1")
    october = dict(account=account, since="2026-10-01T00:00:00Z", until="2026-10-02T00:00:00Z")
    call("send_message", expect_error=True, text="disabled", **target)
    assert call("list_rooms", account=account, query="GENERAL")["rooms"][0]["id"] == "r1"
    latest = call("read_messages", **target)
    assert [m["text"] for m in latest["messages"]] == ["earlier", message["msg"], "mine"]
    assert latest["complete"] and not latest["gaps"] and latest["nextCursor"] is None
    recent = call("read_messages", limit=1, **target)
    assert [m["threadId"] for m in recent["messages"]] == ["m0"] and recent["nextCursor"]
    older = call("read_messages", limit=1, cursor=recent["nextCursor"], **target)
    assert [m["text"] for m in older["messages"]] == [message["msg"]]
    bounded = call("read_messages", until="2026-09-30T09:00:00Z", **target)
    assert [m["text"] for m in bounded["messages"]] == ["earlier"]
    active = call("list_rooms", account=account, since="2026-10-01T00:00:00Z")
    assert {r["id"] for r in active["rooms"]} == {"r1", "r2", "r3"} and active["undatedRooms"] == 0
    assert all(r["lastActivity"].startswith("2026-10-01T") for r in active["rooms"])
    hits = call("search_messages", query="test", **target)["messages"]
    assert [m["text"] for m in hits] == [message["msg"]]
    call("read_messages", expect_error=True, account=account, room="r2")

    asked.clear()
    for limit in (1, 2, 100):
        messages, gaps, complete = walk(call, limit=limit, **october)
        assert sorted(m["id"] for m in messages) == ["m1", "m2", "t0", "t1", "t2", "t3", "t4"], messages
        assert [g["room"] for g in gaps] == ["r2"] and "encrypted" in gaps[0]["reason"] and not complete
    assert "r2" not in asked and "r4" not in asked, asked
    mine, _, _ = walk(call, mine=True, **october)
    assert [(m["id"], m["room"], m["roomName"], m["author"], m["threadId"]) for m in mine] == [
        ("m2", "r1", "general", "alice", "m0")]
    alone, gaps, complete = walk(call, room="r3", **october)
    assert len(alone) == 5 and complete and not gaps
    page = call("list_messages", limit=1, **october)
    call("list_messages", expect_error=True, mine=True, cursor=page["nextCursor"], **october)
    call("list_messages", expect_error=True, room="r2", **october)
    refused.add("r3")
with client() as call:
    messages, gaps, complete = walk(call, **october)
    assert {m["room"] for m in messages} == {"r1"} and not complete
    assert [g["room"] for g in gaps] == ["r2", "r3"] and "HTTP 403" in gaps[1]["reason"], gaps
    assert "private" not in json.dumps(gaps)
    refused.clear()

with running_app(), client("--allow-send") as call, client() as second:
    assert call("list_rooms", account=account, query="general")["rooms"][0]["lastActivity"]
    latest = call("read_messages", **target)["messages"]
    assert [(m["text"], m["outbox"]) for m in latest] == [
        ("earlier", None), ("waiting", "pending"), (message["msg"], None), ("mine", None)]
    assert len(walk(second, **october)[0]) == 7
    assert second("search_messages", query="test", **target)["messages"]
    call("send_message", expect_error=True, text="kept apart", **target)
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
