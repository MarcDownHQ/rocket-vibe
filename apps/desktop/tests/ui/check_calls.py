"""Voice with a pretend sound helper: a room joined, its controls, calls in and out of a direct conversation."""
import json
import os
import pathlib
import urllib.request

import vibez
from app import App

HELPER = pathlib.Path(os.environ["RV_BIN"]).with_name("fake-voice-sidecar")
alice, bob = vibez.people("alice", "bob")
hall = alice.room("Hall", bob)
direct = bob.call("direct-messages", user_id=alice.id)["id"]
with urllib.request.urlopen(f"{vibez.SERVER}/.well-known/vibez") as found:
    EPOCH = json.load(found)["data_epoch"]


def ring():
    (seat,) = [seat for seat in bob.call("live")["data"]["rooms"] if seat["room_id"] == direct]
    joined = bob.call(
        f"rooms/{direct}/voice/join", membership_version=seat["membership_version"], data_epoch=EPOCH, ring=True
    )
    return joined["ring"]["id"]


def state(call):
    return bob.call(f"voice/rings/{call}")["state"]


def last_call():
    calls = [message["system"] for message in bob.messages(direct) if "call" in message]
    return calls[0]["meeting_id"]


with App(server=vibez.SERVER, RV_VOICE_BIN=str(HELPER)) as app:
    app.sign_in(alice.name, vibez.PASSWORD)

    app.click("button", "Hall")
    app.click("button", "Join voice")
    app.wait("label", f"{alice.name} (you)")
    app.click("button", "Mute", which=-1)
    app.wait("button", "Unmute")
    app.click("button", "Unmute", which=-1)
    app.wait("button", "Mute")
    app.click("button", "Turn the camera on")
    app.click("button", "Turn the camera off")
    app.wait("button", "Turn the camera on")
    app.click("button", "Share the screen")
    app.click("page tab", "Windows")
    app.click("page tab", "Screens")
    app.wait("button", "Screen 1")
    app.key("escape")
    app.gone("dialog")
    app.click("button", "React", which=-1)
    app.click("menu item", "🎉")
    app.click("button", "Open the chat")
    app.wait("button", "Voice connected, Hall")
    app.click("button", "Leave voice")
    app.gone("button", "Leave voice")

    call = ring()
    app.wait("label", f"{bob.name} is calling you")
    app.key("escape")
    app.away()
    app.wait("label", "Incoming call")
    app.click("button", "Decline")
    app.gone("dialog")
    app.until("the call declined", lambda: state(call) == "declined")
    bob.call("voice/leave", room_id=direct)

    call = ring()
    app.wait("label", "Incoming call")
    bob.call("voice/leave", room_id=direct)
    app.gone("label", "Incoming call")

    call = ring()
    app.click("button", "Accept")
    app.until("the call answered", lambda: state(call) == "answered")
    app.wait("label", f"{alice.name} (you)")
    app.click("button", "Leave voice", which=-1)
    app.gone("button", "Leave voice")
    bob.call("voice/leave", room_id=direct)

    app.click("button", "Start a call")
    app.wait("button", "Leave voice")
    call = app.until("a call to bob", lambda: [id for id in [last_call()] if state(id) == "ringing"])[0]
    bob.call(f"voice/rings/{call}/decline", body=b"{}")
    app.wait("label", "📞 Declined call")
    app.click("button", "Leave voice", which=-1)
    app.gone("button", "Leave voice")
