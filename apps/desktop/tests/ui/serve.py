"""The app's window over the Model Context Protocol, on standard input and
output: what a screen reader hears of it, and a mouse and a keyboard."""

import base64
import json
import os
import pathlib
import sys

from gi.repository import GLib

import app as screen

MOST, LONGEST = 500, 500
ID = {"type": "string", "description": "A control of the last ui_snapshot."}
TOOLS = {
    "ui_snapshot": ("Lists what the window shows. The IDs of the one before stop working.", {}),
    "ui_screenshot": ("Pictures the window.", {}),
    "ui_click": ("Clicks a control, with the right button to open its menu.", {"id": ID, "right": {"type": "boolean"}}),
    "ui_fill": ("Replaces the text of a field.", {"id": ID, "text": {"type": "string", "maxLength": 32768}}),
    "ui_key": ("Presses a key, such as enter, escape, tab or ctrl+k.", {"key": {"type": "string"}}),
}
OPTIONAL = ("right",)


class Refused(Exception):
    pass


class Window:
    def __init__(self, app):
        self.app = app
        self.first = 0
        self.shown = []

    def item(self, wanted):
        at = int(wanted) - self.first if wanted.isdecimal() else -1
        if not 0 <= at < len(self.shown):
            raise Refused("Unknown control: take a new snapshot")
        return self.shown[at]

    def ui_snapshot(self):
        self.first += len(self.shown)
        self.shown = self.app.items()[:MOST]
        controls = []
        for at, item in enumerate(self.shown):
            control = {"id": str(self.first + at), "role": item.role, "name": item.name[:LONGEST]}
            if item.role == "entry":
                control["value"] = item.text[:LONGEST]
            controls.append(control | {state: True for state in ("focused", "checked", "selected") if item.has(state)})
        return {"type": "text", "text": json.dumps({"controls": controls}, ensure_ascii=False)}

    def ui_screenshot(self):
        file = pathlib.Path(os.environ["RV_UI_HOME"], "window.png")
        screen.picture(file)
        return {"type": "image", "mimeType": "image/png", "data": base64.b64encode(file.read_bytes()).decode()}

    def ui_click(self, id, right=False):
        self.item(id).point("b3c" if right else "b1c")
        return {"type": "text", "text": "Clicked"}

    def ui_fill(self, id, text):
        item = self.item(id)
        if item.role not in ("entry", "password text"):
            raise Refused("Not a field")
        item.point()
        self.app.until("focus on it", lambda: item.has("focused"))
        self.app.key("ctrl+a", "backspace")
        self.app.type(text)
        if item.role == "entry":
            self.app.until("the text in it", lambda: item.text == text)
        return {"type": "text", "text": "Filled"}

    def ui_key(self, key):
        *held, last = key.split("+")
        if not all(one in screen.HELD for one in held) or not (last in screen.KEYS or len(last) == 1):
            raise Refused("Unknown key")
        self.app.key(key)
        return {"type": "text", "text": "Pressed"}

    def call(self, name, arguments):
        try:
            if name not in TOOLS:
                raise Refused("Unknown tool")
            return {"content": [getattr(self, name)(**arguments)]}
        except (Refused, TypeError, screen.Failed, screen.Moved, GLib.Error) as error:
            return {"content": [{"type": "text", "text": str(error)}], "isError": True}


def described(name):
    words, taken = TOOLS[name]
    needed = [one for one in taken if one not in OPTIONAL]
    schema = {"type": "object", "properties": taken, "required": needed, "additionalProperties": False}
    return {"name": name, "description": words, "inputSchema": schema}


def answer(window, method, params):
    match method:
        case "initialize":
            server = {"name": "rocket-vibe-ui", "version": "1"}
            return {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}, "serverInfo": server}
        case "ping":
            return {}
        case "tools/list":
            return {"tools": [described(name) for name in TOOLS]}
        case "tools/call":
            return window.call(params.get("name"), params.get("arguments") or {})


replies = open(int(os.environ.get("RV_UI_REPLIES", sys.stdout.fileno())), "w")

with screen.App(server=os.environ.get("RV_UI_SERVER")) as app:
    app.wait("frame")
    window = Window(app)
    for line in sys.stdin:
        asked = json.loads(line)
        if "id" not in asked:
            continue
        told = answer(window, asked["method"], asked.get("params") or {})
        reply = {"error": {"code": -32601, "message": "Unknown method"}} if told is None else {"result": told}
        print(json.dumps({"jsonrpc": "2.0", "id": asked["id"]} | reply), file=replies, flush=True)
