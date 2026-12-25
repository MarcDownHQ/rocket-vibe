"""Signing in, staying signed in across a restart, signing out."""

import vibez
from app import App

(alice,) = vibez.people("alice")

with App(server=vibez.SERVER) as app:
    app.wait("label", containing="Vibez", seconds=30)
    app.click("entry", "Username or email")
    app.type(alice.name)
    app.click("password text")
    app.type("not the password")
    app.enter("notification", None, "rejected")
    app.click("password text")
    app.key("ctrl+a")
    app.type(vibez.PASSWORD)
    app.enter()

with App(server=vibez.SERVER) as app:
    app.wait("button", "New conversation")
    app.click("button", "My account, settings and sign out")
    app.click(name="Sign out")
    app.wait("entry", "Server address")
