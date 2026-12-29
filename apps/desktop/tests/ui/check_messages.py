"""Writing, answering, editing, reacting, deleting, and what others then see."""

import vibez
from app import App

alice, bob = vibez.people("alice", "bob")
name = "Messages"
room = bob.room(name, alice)
bob.send(room, "a question")


def seen():
    return [message["text"] for message in bob.messages(room)]


def quoted(message):
    return [quote["excerpt"]["text"] for quote in message.get("quotes", [])]


with App(server=vibez.SERVER) as app:
    app.sign_in(alice.name, vibez.PASSWORD)
    app.click("button", name)
    app.wait("label", "a question")
    assert 'could not find asset at path "icons/' not in app.log.read_text(), "Missing toolbar icons"
    app.click("entry", "Message")
    app.type("first line")
    app.key("shift+enter")
    app.type("second line")
    app.key("enter")
    app.wait("label", "first line\nsecond line")
    app.until("the message at bob's", lambda: "first line\nsecond line" in seen())

    app.act("first line\nsecond line", "Edit")
    app.wait("button", "Save")
    app.key("ctrl+a")
    app.type("changed")
    app.key("shift+enter")
    app.type("twice")
    app.key("enter")
    app.wait("label", "changed\ntwice")
    app.until("the edit at bob's", lambda: "changed\ntwice" in seen())

    app.act("changed\ntwice", "Delete")
    app.wait("dialog")
    app.key("escape")
    app.gone("dialog")
    assert "changed\ntwice" in seen()
    app.act("changed\ntwice", "Delete")
    app.wait("dialog")
    app.away()
    app.gone("dialog")
    assert "changed\ntwice" in seen()
    app.act("changed\ntwice", "Delete")
    app.click("button", "Delete")
    app.gone("label", "changed\ntwice")
    app.until("the deletion at bob's", lambda: "changed\ntwice" not in seen())

    app.act("a question", "Reply")
    app.click("entry", "Message")
    app.type("an answer")
    app.key("enter")
    app.wait("label", "an answer")
    app.until("the quote at bob's", lambda: [one for one in bob.messages(room) if quoted(one) == ["a question"]])

    app.act("an answer", "Reply in thread")
    app.wait("label", "Thread")
    app.click("entry", "Message")
    app.type("in the thread")
    app.key("enter")
    app.wait("label", "in the thread")
    app.click("button", "Back")
    app.wait("button", "1 reply")

    assert not app.find("button", "Jump to the latest messages")

    app.click("label", "an answer", button="b3c", which=-1)
    app.click("button", ":+1:")
    app.gone("menu item")
    app.click("button", ":thumbsup: 1")
    app.gone("button", ":thumbsup: 1")
