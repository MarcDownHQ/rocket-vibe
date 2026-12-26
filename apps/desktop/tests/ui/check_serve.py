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


def controls(role=None):
    found = json.loads(call("ui_snapshot")["text"])["controls"]
    return [one for one in found if role in (None, one["role"])]


def username():
    (user,) = [item for item in controls("entry") if item["name"] == "Username or email"]
    return user


with subprocess.Popen([sys.executable, server], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as app:
    request("initialize", protocolVersion="2025-11-25", capabilities={}, clientInfo={"name": "check", "version": "1"})
    assert {tool["name"] for tool in request("tools/list")["tools"]} == {
        "ui_snapshot", "ui_screenshot", "ui_click", "ui_fill", "ui_key",
    }  # fmt: skip
    end = time.monotonic() + 20
    while not any("Vibez" in item["name"] for item in controls("status bar")):
        assert time.monotonic() < end, "Vibez server not recognised"
        time.sleep(0.2)
    call("ui_fill", id=username()["id"], text="Zoë")
    assert username()["value"] == "Zoë"
    (password,) = controls("password text")
    call("ui_fill", id=password["id"], text="hidden-example")
    assert "hidden-example" not in str(controls())
    call("ui_fill", refused=True, id=password["id"], text="too late")
    call("ui_key", refused=True, key="nothing")
    call("ui_key", key="tab")
    picture = base64.b64decode(call("ui_screenshot")["data"])
    assert picture.startswith(b"\x89PNG\r\n\x1a\n") and len(picture) > 5000
    app.stdin.close()
    assert app.wait(20) == 0
    assert app.stdout.read() == ""
