"""A room looked after: renamed, its members, favorites, a quote carried elsewhere, read-only, left."""
import vibez
from app import App

alice, bob = vibez.people("alice", "bob")
mine = alice.room("Workshop", bob)
theirs = bob.room("Quiet", alice)
bob.send(mine, "carry this elsewhere")


def about(room):
    return alice.call(f"rooms/{room}")


def typing(person, room):
    (seat,) = [seat for seat in person.call("live")["data"]["rooms"] if seat["room_id"] == room]
    version = seat["membership_version"]
    person.call(f"rooms/{room}/typing", "PUT", active=True, membership_version=version)


def read_only(person, room, on):
    known = person.call(f"rooms/{room}")
    person.call(
        f"rooms/{room}", "PATCH", operation_id=vibez.operation(), expected_revision=known["revision"],
        name=known["room"]["name"], private=True, topic="", description="", announcement="", read_only=on,
    )


def fill(app, field, text):
    app.click("entry", field)
    app.key("ctrl+a")
    app.type(text)


def role(room, person):
    (found,) = [m["role"] for m in alice.call(f"rooms/{room}/members")["members"] if m["user"]["id"] == person.id]
    return found


with App(server=vibez.SERVER) as app:
    app.sign_in(alice.name, vibez.PASSWORD)
    app.click("button", "Workshop")

    typing(bob, mine)
    app.wait("label", f"{bob.name} is typing…")

    app.click("button", "Workshop, Room information")
    app.click("button", "Edit room")
    fill(app, "Room name", "Atelier")
    fill(app, "Topic", "about **wood**")
    app.click("button", "Save")
    app.until("the new name saved", lambda: about(mine)["room"]["name"] == "Atelier")
    assert about(mine)["topic"] == "about **wood**"
    app.gone("entry", "Room name")
    app.wait("label", "about wood")
    app.key("escape")
    app.gone("dialog")
    app.wait("button", "Atelier, Room information")

    app.click("button", "Atelier, Room information")
    app.click("button", "Add to favorites")
    app.wait("button", "Remove from favorites")
    app.click("button", "Show members")
    handles = lambda: [item.name for item in app.find("label", containing=" · @")]
    row = [bob.name in handle for handle in app.until("the members", handles)].index(True)
    app.click("button", "Moderator", which=row)
    assert role(mine, bob) == "member"
    app.click("button", "Apply role")
    app.until("the role changed", lambda: role(mine, bob) == "moderator")
    app.gone("button", "Apply role")
    app.key("escape")
    app.gone("dialog")

    app.act("carry this elsewhere", "Quote in another conversation")
    app.click("button", "Quiet", which=-1)
    app.wait("button", "Quiet, Room information")
    app.click("entry", "Message")
    app.type("seen over there")
    app.key("enter")
    sent = lambda: [m for m in bob.messages(theirs) if m["text"] == "seen over there"]
    (message,) = app.until("the quote sent", sent)
    assert message["quotes"][0]["reference"]["room_id"] == mine

    read_only(bob, theirs, True)
    app.wait("label", "This channel is read-only.")
    app.gone("entry", "Message")
    read_only(bob, theirs, False)
    app.wait("entry", "Message")

    app.click("button", "Quiet, Room information")
    app.click("button", "Leave room")
    app.click("button", "Cancel")
    assert about(theirs)["member_count"] == 2
    app.click("button", "Leave room")
    app.wait("button", "Cancel")
    app.click("button", "Leave room", which=-1)
    app.until("the room left", lambda: bob.call(f"rooms/{theirs}")["member_count"] == 1)
    app.gone("button", "Quiet")

    app.click("button", "Atelier")
    app.click("button", bob.name)
    app.wait("button", "Connected")
    app.click("button", "Message")
    app.wait("button", f"{bob.name}, Room information")
