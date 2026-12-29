"""Messages sent later, stickers, and the picture of a room."""

import datetime
import os
import pathlib
import urllib.request

import app as screen
import vibez
from app import App
from chooser import Chooser

alice, bob = vibez.people("alice", "bob")
room = alice.room("Later", bob)
bob.send(room, "hello")
picture = pathlib.Path(os.environ["RV_UI_HOME"], "picture.png")
screen.picture(picture)
tomorrow = datetime.date.today() + datetime.timedelta(days=1)


def planned():
    return {message["text"]: message["send_at"] for message in alice.call("scheduled")["messages"]}


def room_picture(person):
    (revision,) = [found["revision"] for found in person.call("rooms") if found["id"] == room]
    asked = urllib.request.Request(f"{vibez.SERVER}/api/v1/rooms/{room}/avatar?revision={revision}")
    asked.add_header("Authorization", f"Bearer {person.token}")
    with urllib.request.urlopen(asked) as answer:
        return answer.read()


def write(app, text, when):
    app.click("entry", "Message")
    app.type(text)
    app.click("button", "Send later")
    app.click("menu item", when)


with Chooser(picture.parent, picture), App(server=vibez.SERVER) as app:
    app.sign_in(alice.name, vibez.PASSWORD)
    app.click("button", "Later")
    app.wait("label", "hello")

    write(app, "in an hour", "In 1 hour")
    app.wait("button", "1 scheduled")
    write(app, "another day", "Pick a time")
    app.click("button", f"{tomorrow:%A} {tomorrow.day} {tomorrow:%B %Y}")
    for field, value in (("Hour", "09"), ("Minute", "29")):
        app.click("entry", field)
        app.key("ctrl+a")
        app.type(value)
    app.click("button", "Minute +")
    app.click("button", "Schedule")
    app.gone("dialog")
    app.wait("button", "2 scheduled")
    at = datetime.datetime.fromisoformat(planned()["another day"]).astimezone()
    assert (at.date(), at.hour, at.minute) == (tomorrow, 9, 30), at
    app.click("button", "2 scheduled")
    app.wait(containing="in an hour")
    app.click("button", "Cancel")
    app.wait("button", "1 scheduled")
    assert list(planned()) == ["another day"]
    app.key("escape")

    app.click("button", "Share something")
    app.click("menu item", "Sticker shelf")
    app.click("entry", "Search / name")
    app.type("Cat")
    app.click("entry", "Image link")
    app.type("https://example.test/cat.gif")
    app.click("button", "Add")
    app.wait("button", "Remove")
    app.click("button", "Send", which=-1)
    app.gone("dialog")
    app.wait("label", "Cat")
    app.until("the sticker at bob's", lambda: "https://example.test/cat.gif" in str(bob.messages(room)))
    app.click("button", "Share something")
    app.click("menu item", "Sticker shelf")
    app.click("button", "Remove")
    app.wait("label", "No images. Search or add a link.")
    app.key("escape")
    app.gone("dialog")

    app.click("button", "Later, Room information")
    app.click("button", "Change channel image…")
    app.wait("label", "Saved")
    assert room_picture(bob).startswith(b"\x89PNG")
