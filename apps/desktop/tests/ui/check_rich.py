"""Rich messages, with the same words again and again in one message."""

import vibez
from app import App

alice, bob = vibez.people("alice", "bob")
room = bob.room("Rich", alice)
MESSAGES = [
    "# Title\n\nsame\n\nsame\n\n- one\n- one\n- one\n\n1. first\n2. first\n\n> quoted\n> quoted",
    "| a | a |\n|---|---|\n| x | x |\n| x | x |\n\n```\ncode\n```\n\n```\ncode\n```",
    "**bold** and *italic* and ~~struck~~ and `code` and https://example.org and https://example.org",
    ":smile: :smile: :missing_emoji: :missing_emoji:",
    "😀",
]
for text in MESSAGES:
    bob.send(room, text)
bob.send(room, "the last one")

with App(server=vibez.SERVER) as app:
    app.sign_in(alice.name, vibez.PASSWORD)
    app.click("button", "Rich")
    app.wait("label", "the last one", which=1)
    app.scroll("label", "the last one", up=True, until=lambda: app.find("label", "Title"))
    assert len(app.find("label", "one")) == 3
    assert len(app.find("label", "•")) == 3
