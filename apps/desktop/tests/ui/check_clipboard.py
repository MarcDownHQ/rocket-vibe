"""Files copied in a file manager, and what is selected pasted by a middle click."""

import os
import pathlib
import subprocess

import vibez
from app import App

alice, bob = vibez.people("alice", "bob")
room = bob.room("Clipboard", alice)
bob.send(room, "selected here")
notes = pathlib.Path(os.environ["RV_UI_HOME"]) / "notes.txt"
notes.write_text("plain words\n")


def copy(text, selection, target):
    # It stays behind to give the text out, so it must not hold our output.
    quiet = {"stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL}
    subprocess.run(["xclip", "-selection", selection, "-target", target], input=text, text=True, check=True, **quiet)


def selected():
    asked = ["timeout", "3", "xclip", "-selection", "primary", "-o"]
    return subprocess.run(asked, capture_output=True, text=True).stdout


with App(server=vibez.SERVER) as app:
    app.sign_in(alice.name, vibez.PASSWORD)
    app.click("button", "Clipboard")
    app.wait("label", "selected here")

    copy(f"{notes.as_uri()}\r\n", "clipboard", "text/uri-list")
    app.click("entry", "Message")
    app.key("ctrl+v")
    app.wait("button", "notes.txt, Preview")
    app.click("button", "Remove")

    copy("from elsewhere", "primary", "UTF8_STRING")
    app.click("entry", "Message", button="b2c")
    app.until("the pasted words", lambda: app.wait("entry", "Message").text == "from elsewhere")

    app.click("label", "selected here", button="b1d", which=-1)
    app.until("the word selected", lambda: selected() in ("selected", "here"))
