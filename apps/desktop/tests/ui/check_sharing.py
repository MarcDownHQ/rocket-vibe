"""What people share in a room: a poll, a game night, notes, a reminder, a pinned message."""
import datetime

import vibez
from app import App

alice, bob = vibez.people("alice", "bob")
hall = alice.room("Hall", bob)
alice.room("Elsewhere", bob)
alice.send(hall, "water the plants")
bob.send(hall, "the weather is nice")


def share(app, kind):
    app.click("button", "Share something")
    app.click("menu item", kind)


def fill(app, field, text):
    app.click("entry", containing=field)
    app.key("ctrl+a")
    app.type(text)


with App(server=vibez.SERVER) as app:
    app.sign_in(alice.name, vibez.PASSWORD)
    app.click("button", "Hall")

    share(app, "Quick poll")
    fill(app, "Title", "Lunch?")
    fill(app, "Options", "Pizza | Soup")
    app.click("button", "Post")
    app.click("radio button", "Soup · 0")
    app.until("the choice ticked", lambda: app.wait("radio button", "Soup · 0").has("checked"))
    app.click("button", "Elsewhere")
    app.gone("radio button", "Soup · 0")
    app.click("button", "Hall")
    app.until("the choice kept", lambda: app.wait("radio button", "Soup · 0").has("checked"))
    app.click("button", "Vote")
    assert app.wait("radio button", "Soup · 1").has("checked")
    assert not app.wait("radio button", "Pizza · 0").has("checked")
    app.click("button", "Close poll")
    app.wait("label", "Poll closed")
    app.gone("button", "Vote")

    share(app, "Game night")
    fill(app, "Title", "Chess")
    fill(app, "Date in your timezone", "someday")
    app.click("button", "Post")
    app.wait("label", "Check the date and time.")
    soon = datetime.datetime.now() + datetime.timedelta(days=3)
    fill(app, "Date in your timezone", soon.strftime("%Y-%m-%d 21:30"))
    app.click("button", "Post")
    app.click("button", "Going · 0")
    app.wait("button", "Going · 1")
    app.click("button", "Remind me beforehand")
    app.wait("label", containing="Reminder set for")

    app.click("button", "Notes")
    app.click("button", "Edit")
    app.click("entry", "Notes")
    app.type("remember the milk")
    app.click("button", "Save")
    app.until("the notes saved", lambda: alice.call(f"rooms/{hall}/notes")["body"] == "remember the milk")
    app.click("button", "Close notes")

    app.act("the weather is nice", "Remind me")
    app.click("menu item", "In 1 hour")
    app.wait("label", containing="Reminder set for")
    app.act("water the plants", "Pin")
    app.click("button", "Pinned and starred")
    app.wait("dialog")
    app.wait("label", "water the plants", which=1)
    app.key("escape")
    app.gone("dialog")

    app.click("button", "Search in room")
    app.click("entry", "Search messages")
    app.type("weather")
    app.wait("label", "the weather is nice", which=1)
