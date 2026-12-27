"""Exercise the GTK MCP launcher offline after a debug build."""

import base64
import json
import os
from pathlib import Path
import subprocess
import time

launcher = Path(__file__).resolve().parents[1] / "scripts" / "mcp-ui.sh"


def request(method, params=None, notify=False):
    data = dict(jsonrpc="2.0", method=method, params=params or {})
    if not notify:
        data["id"] = method
    print(json.dumps(data), file=app.stdin, flush=True)
    if not notify:
        reply = json.loads(app.stdout.readline())
        assert reply["id"] == method and "result" in reply, reply
        return reply["result"]


def call(name, expect_error=False, **args):
    result = request("tools/call", dict(name=name, arguments=args))
    assert result.get("isError", False) == expect_error, result
    return result["content"][0]


def controls():
    return json.loads(call("ui_snapshot")["text"])["controls"]


def screenshot():
    image = call("ui_screenshot")
    assert image["mimeType"] == "image/png"
    data = base64.b64decode(image["data"], validate=True)
    assert data.startswith(b"\x89PNG\r\n\x1a\n") and len(data) > 5000
    return data


with subprocess.Popen(
    [launcher], env={**os.environ, "RV_APP": "gtk"}, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
) as app:
    request("initialize", dict(protocolVersion="2025-11-25", capabilities={}, clientInfo=dict(name="test", version="1")))
    request("notifications/initialized", notify=True)
    names = {t["name"] for t in request("tools/list")["tools"]}
    assert names == {"ui_snapshot", "ui_screenshot", "ui_click", "ui_fill", "ui_select"}
    deadline = time.monotonic() + 10
    while True:
        items = controls()
        entries = [item for item in items if item["type"] == "GtkEntry"]
        if len(entries) >= 3 or time.monotonic() > deadline:
            break
    assert len(entries) >= 3, items
    first = screenshot()
    user = next(e["id"] for e in entries if e["placeholder"] == "jane.doe")
    password = next(e["id"] for e in entries if e["value"] is None)
    kind = next(item for item in items if item["type"] == "GtkDropDown")
    call("ui_select", id=kind["id"], index=999, expect_error=True)
    call("ui_select", id=kind["id"], index=1)
    call("ui_fill", id=user, text="Zoë")
    call("ui_fill", id=password, text="hidden-example")
    items = controls()
    assert any(item.get("value") == "Zoë" for item in items)
    assert "hidden-example" not in str(items)
    assert any(item.get("index") == 1 for item in items)
    call("ui_fill", id=user, text="stale", expect_error=True)
    logo = next(item["parentId"] for item in items if item.get("label") == "🦄")
    for _ in range(9):
        call("ui_click", id=logo)
    assert any("Slack" in item.get("options", []) for item in controls())
    assert screenshot() != first
    app.stdin.close()
    assert app.wait(timeout=90) == 0
    assert app.stdout.read() == ""
print("GTK MCP smoke passed")
