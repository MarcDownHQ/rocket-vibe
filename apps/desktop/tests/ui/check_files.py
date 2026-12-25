"""Sending files and pictures, seeing them, opening and saving them."""

import os
import pathlib
import subprocess

import app as screen
import vibez
from app import App
from chooser import Chooser

alice, bob = vibez.people("alice", "bob")
room = bob.room("Files", alice)
home = pathlib.Path(os.environ["RV_UI_HOME"])
chosen, saved = home / "chosen", home / "saved"
chosen.mkdir()
saved.mkdir()
notes, picture = chosen / "notes.txt", chosen / "picture.png"
notes.write_text("plain words\n")
screen.picture(picture)

with Chooser(saved, notes, picture), App(server=vibez.SERVER) as app:
    app.sign_in(alice.name, vibez.PASSWORD)
    app.click("button", "Files")
    app.click("button", "Attach files")
    app.wait("button", "notes.txt, Preview")
    app.wait("button", "picture.png, Preview")
    app.click("entry", "Message")
    app.type("two files")
    app.click("button", "Send")
    app.gone("button", "Remove")
    app.wait("label", "two files")
    app.wait("button", "picture.png")
    names = [file["filename"] for message in bob.messages(room) for file in message.get("files", [])]
    assert sorted(names) == ["notes.txt", "picture.png"], names

    app.click("button", "Download")
    app.wait("label", "Saved to Downloads: notes.txt")
    assert (home / "notes.txt").read_text() == "plain words\n"

    app.click("button", "picture.png")
    app.click("button", "Save as…")
    app.until("the saved picture", (saved / "picture.png").exists)
    app.key("escape")
    app.gone("dialog")
    app.click("button", "picture.png")
    app.wait("dialog")
    app.away()
    app.gone("dialog")

    app.act("notes.txt", "Delete")
    app.click("button", "Delete")
    app.gone("label", "notes.txt")

    # As a file manager copies them: the files, and not a word.
    quiet = {"stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL}
    copied = ["xclip", "-selection", "clipboard", "-target", "text/uri-list"]
    subprocess.run(copied, input=f"{notes.as_uri()}\r\n", text=True, check=True, **quiet)
    app.click("entry", "Message")
    app.key("ctrl+v")
    app.wait("button", "notes.txt, Preview")
