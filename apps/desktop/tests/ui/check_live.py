"""A conversation that others write in: what comes in, older messages, and
what is still there after a restart without the server."""

import vibez
from app import App
from relay import Relay

alice, bob = vibez.people("alice", "bob")
name = "Live"
room = bob.room(name, alice)
for number in range(120):
    bob.send(room, f"message {number}")

relay = Relay(vibez.SERVER)
with App(server=relay.address) as app:
    app.sign_in(alice.name, vibez.PASSWORD)
    app.click("button", name)
    app.wait("label", "message 119", which=1)
    sent = bob.send(room, "live")
    app.wait("label", "live", which=1)
    bob.edit(sent, "edited")
    app.wait("label", "edited", which=1)

    app.scroll("label", "edited", up=True, until=lambda: app.find("label", "message 0"))
    app.click("button", "Jump to the latest messages")
    app.wait("label", "edited", which=1)

    relay.cut()
    app.gone("button", "Connected", seconds=60)
    bob.send(room, "meanwhile")
    relay.restore()
    app.wait("button", "Connected", seconds=60)
    app.wait("label", "meanwhile", which=1)

relay.cut()
with App(server=relay.address) as app:
    app.click("button", name)
    app.wait("label", "meanwhile", which=1)
