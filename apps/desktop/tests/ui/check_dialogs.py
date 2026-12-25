"""Menus, pages and dialogs open, and close with Escape and with a click
beside them. A debug build also stops on two texts a screen reader could not
tell apart, so opening them all is a check of its own."""

import vibez
from app import App

alice, bob = vibez.people("alice", "bob")
name = "Dialogs"
room = bob.room(name, alice)
bob.send(room, "hello")
bob.send(bob.room("Unread, so that the list has sections", alice), "hello there")

DIALOGS = {
    "Activity (Ctrl+Shift+A)": "Activity",
    "Create a channel": "Create a channel",
    f"{name}, Room information": "Media and files",
    "Pinned and starred": "Pinned",
    "Search in room": "Search messages",
}
MENUS = {
    "New conversation": "New message",
    "Presence": "Away",
    "My account, settings and sign out": "Sign out",
    "Share something": "Quick poll",
}

with App(server=vibez.SERVER) as app:
    app.sign_in(alice.name, vibez.PASSWORD)
    app.click("button", name)
    app.wait("label", "hello")
    for leave in (lambda: app.key("escape"), app.away):
        for button, shown in DIALOGS.items():
            app.click("button", button)
            app.wait("dialog")
            app.wait(name=shown)
            leave()
            app.gone("dialog")
        for button, shown in MENUS.items():
            app.click("button", button)
            app.wait("menu item", shown)
            leave()
            app.gone("menu item")
        app.click("button", "Emoji")
        app.wait("page tab", "flags")
        leave()
        app.gone("page tab", "flags")

    for item in ("Quick poll", "Game night", "Sticker shelf"):
        app.click("button", "Share something")
        app.click("menu item", item)
        app.wait("dialog")
        app.key("escape")
        app.gone("dialog")
    app.click("entry", "Message")
    app.type("later")
    app.click("button", "Send later")
    app.click("menu item", "Pick a time")
    app.wait("dialog")
    app.key("escape")
    app.gone("dialog")
    app.act("hello", "Remind me")
    app.click("menu item", "Pick a time")
    app.wait("dialog")
    app.away()
    app.gone("dialog")

    app.click("button", "Threads")
    app.click("button", "Back to the rooms")
    app.click("button", "Notes")
    app.click("button", "Close notes")

    app.click("button", "My account, settings and sign out")
    app.click("menu item", "Settings")
    for tab in app.until("the settings", lambda: app.find("page tab")):
        app.click("page tab", tab.name)
        app.until(f"the page {tab.name}", lambda: len(app.find("label", tab.name)) > 1)
        app.named(tab.name)
    app.click("page tab", "My account")
    for shown in 1, 2:
        app.click("button", "My profile")
        app.click("button", "Save")
        app.until("the notice", lambda: len(app.find("label", "Saved")) == shown)
    app.key("escape")
    app.gone("dialog")
