"""An encrypted room between two accounts of the app: identities, approvals, a group, messages the server cannot read."""
import vibez
from app import App, Failed
from relay import Relay

alice, bob = vibez.people("alice", "bob")
hall = alice.room("Hall", bob)
for person in (alice, bob):
    person.send(hall, f"{person.name} is here")


def identity(app):
    app.click("button", "My account, settings and sign out")
    app.click("menu item", "Settings")
    app.click("page tab", "Encryption")
    app.wait("label", "This device has no encryption identity yet")
    app.click("button", "Create identity or accept the displayed fingerprint")
    app.wait("label", "Identity created: approve this device")
    app.click("button", "Review this device’s request")
    approval = "Approve the displayed fingerprints"
    app.until("the device request reviewed", lambda: app.wait("button", approval).has("sensitive"))
    app.click("button", approval)
    app.wait("label", containing="Approval ready")
    app.click("button", "Install approval and register this device")
    app.wait("label", "Identity and device registered")
    app.key("escape")
    app.gone("dialog")


def close_pair(app):
    app.key("escape")
    app.until("only the parent dialog", lambda: len(app.find("dialog")) == 1)
    app.key("escape")
    app.gone("dialog")


def act(app, person, room):
    target = f" · @{person.name}"
    if not app.find("button", containing=target):
        app.click("button", containing=" · @")
        app.click("button", containing=target)
        app.gone("menu item")
    app.wait("button", containing=target)
    app.wait("label", person.name)
    app.click("button", room)
    app.wait("button", f"{room}, Room information")


def shown_fingerprint(app):
    return app.until("the fingerprint", lambda: [item.name for item in app.find("label") if len(item.name) == 64])[0]


def approve(app, person, compared=False):
    app.click("button", person.name)
    app.click("button", "Verify encryption identity")
    app.click("button", "Save this fingerprint as unverified")
    app.wait("label", "Fingerprint saved, unverified")
    if compared:
        shown = shown_fingerprint(app)
        app.click("entry", "Fingerprint confirmed by this person")
        app.type(shown)
        app.click("button", "Mark the compared fingerprint verified")
        app.wait("label", "Fingerprint verified")
    app.click("button", "Review this device")
    app.click("button", "Approve this device certificate")
    app.wait("label", "Certificate approved")
    close_pair(app)


def encryption(app, room):
    title = f"{room}, Room information"
    app.click("button", title)
    try:
        app.wait("dialog", seconds=3)
    except Failed:
        app.click("button", title)
    app.click("button", "Room encryption")
    app.wait("button", "Prepare this device for invitations")


def confirm(app, review):
    app.click("button", review)
    app.click("button", "Confirm this review")
    app.wait("label", "Group recorded on this device")
    fingerprint = shown_fingerprint(app)
    close_pair(app)
    return fingerprint


def say(app, text):
    def focus():
        if app.find("label", "Group recorded on this device"):
            close_pair(app)
            return False
        fields = app.find("entry", "Message")
        if not fields:
            return False
        if fields[0].has("focused"):
            return True
        app.click("entry", "Message")
        return False

    app.until("focus on the message field", focus, seconds=60)
    app.type(text)
    app.until("the complete draft", lambda: app.wait("entry", "Message").text == text)
    app.key("enter")
    app.wait("label", text, seconds=60)


relay = Relay(vibez.SERVER)
with App(server=relay.address) as app:
    app.sign_in(alice.name, vibez.PASSWORD)
    identity(app)
    app.click("button", containing=f" · @{alice.name}")
    app.click("menu item", "Add a server")
    app.wait("button", "Back to my account")
    app.sign_in(bob.name, vibez.PASSWORD)
    identity(app)

    act(app, bob, "Hall")
    approve(app, alice)
    encryption(app, "Hall")
    app.click("button", "Prepare this device for invitations")
    app.until("the invitations ready", lambda: app.wait("button", "Refresh").has("sensitive"))
    close_pair(app)
    act(app, alice, "Hall")
    approve(app, bob, compared=True)

    safe = alice.room("Safe", bob)
    app.wait("button", "Safe")
    act(app, alice, "Safe")
    encryption(app, "Safe")
    app.click("check box", containing=bob.name)
    relay.hush()
    created = confirm(app, "Review group creation")
    say(app, "only for bob")
    relay.speak()

    act(app, bob, "Safe")
    app.wait("label", "Unlock the room to write in it.")
    assert not app.find("label", "only for bob")
    encryption(app, "Safe")
    assert confirm(app, "Review admission or update") == created
    app.wait("label", "only for bob")
    say(app, "and only for alice")

    act(app, alice, "Safe")
    app.wait("label", "and only for alice")
    assert "only for" not in str(bob.messages(safe))

relay = Relay(vibez.SERVER)
with App(server=relay.address) as app:
    app.wait("button", "Safe")
    act(app, bob, "Safe")
    app.wait("label", "only for bob")
    say(app, "still here")
    act(app, alice, "Safe")
    app.wait("label", "still here")
