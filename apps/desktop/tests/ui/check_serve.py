"""Driving the window over the Model Context Protocol."""

import base64
import json
import pathlib
import subprocess
import sys
import time

server = pathlib.Path(__file__).with_name("serve.py")


def request(method, **params):
    print(json.dumps({"jsonrpc": "2.0", "id": method, "method": method, "params": params}), file=app.stdin, flush=True)
    reply = json.loads(app.stdout.readline())
    assert reply["id"] == method and "result" in reply, reply
    return reply["result"]


def call(name, refused=False, **arguments):
    told = request("tools/call", name=name, arguments=arguments)
    assert told.get("isError", False) == refused, told
    return told["content"][0]


def controls():
    return json.loads(call("ui_snapshot")["text"])["controls"]


def field(snapshot, role, name):
    (found,) = [one for one in snapshot if one["role"] == role and one["name"] == name]
    return found


with subprocess.Popen([sys.executable, server], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as app:
    request("initialize", protocolVersion="2025-11-25", capabilities={}, clientInfo={"name": "check", "version": "1"})
    assert {tool["name"] for tool in request("tools/list")["tools"]} == {
        "ui_snapshot", "ui_screenshot", "ui_click", "ui_fill", "ui_key",
    }  # fmt: skip
    end = time.monotonic() + 30
    while time.monotonic() < end:
        snapshot = controls()
        if any(one["role"] == "status bar" and "Vibez" in one["name"] for one in snapshot):
            break
        time.sleep(0.2)
    else:
        raise AssertionError("Vibez server was not detected")
    username = field(snapshot, "entry", "Username or email")
    call("ui_fill", id=username["id"], text="Zoë")
    snapshot = controls()
    assert field(snapshot, "entry", "Username or email")["value"] == "Zoë"
    password = field(snapshot, "password text", "Password")
    call("ui_fill", id=password["id"], text="hidden-example")
    snapshot = controls()
    assert field(snapshot, "password text", "Password")["focused"]
    assert "hidden-example" not in str(snapshot)
    call("ui_fill", refused=True, id=password["id"], text="too late")
    call("ui_key", refused=True, key="nothing")
    call("ui_key", key="tab")
    picture = base64.b64decode(call("ui_screenshot")["data"])
    assert picture.startswith(b"\x89PNG\r\n\x1a\n") and len(picture) > 5000
    app.stdin.close()
    assert app.wait(20) == 0
    assert app.stdout.read() == ""
