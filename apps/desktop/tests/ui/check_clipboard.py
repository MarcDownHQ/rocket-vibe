"""File manager paste, middle click and Shift+Insert from a system emoji picker."""

import os
import pathlib
import subprocess

import vibez
import x11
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


def selected(selection="primary"):
    asked = ["timeout", "3", "xclip", "-selection", selection, "-o"]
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

    insert = f"shift+#{x11.code(0xFF63)}"

    def pick_emoji(expected):
        app.click("label", "selected here", which=-1)
        app.until("focus outside the draft", lambda: not app.wait("entry", "Message").has("focused"))
        copy("🥰", "clipboard", "UTF8_STRING")
        app.key(insert)
        app.until("emoji in the draft", lambda: app.wait("entry", "Message").text == expected)
        app.until("focus back in the draft", lambda: app.wait("entry", "Message").has("focused"))

    pick_emoji("from elsewhere🥰")
    app.key(insert)
    app.until("one more emoji", lambda: app.wait("entry", "Message").text == "from elsewhere🥰🥰")

    app.act("selected here", "Reply in thread")
    app.wait("label", "Thread")
    pick_emoji("🥰")
    app.click("button", "Back")
    app.gone("label", "Thread")
    app.until("the room draft restored", lambda: app.wait("entry", "Message").text == "from elsewhere🥰🥰")

    app.key("ctrl+k")
    app.wait("dialog")
    copy("Clipboard", "clipboard", "UTF8_STRING")
    app.key(insert)
    app.until("paste in the switcher", lambda: any(e.text == "Clipboard" for e in app.find("entry")))
    app.key("escape")
    app.gone("dialog")
    assert app.wait("entry", "Message").text == "from elsewhere🥰🥰"

    app.click("label", "selected here", button="b1d", which=-1)
    app.until("the word selected", lambda: selected() in ("selected", "here"))

    draft = "from elsewhere🥰🥰"
    app.click("entry", "Message")
    app.key("ctrl+a", "ctrl+c")
    app.until("Copy takes the draft", lambda: selected("clipboard") == draft)

    app.click("label", "selected here", button="b1d", which=-1)
    app.key("ctrl+c")
    app.until("Copy takes the message", lambda: selected("clipboard") in ("selected", "here"))
    copy("!", "clipboard", "UTF8_STRING")
    app.key(insert)
    app.until("the draft selection collapsed", lambda: app.wait("entry", "Message").text == draft + "!")
