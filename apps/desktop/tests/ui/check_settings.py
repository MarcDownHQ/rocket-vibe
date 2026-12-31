"""Every page of the settings opens with a name on all it asks, and a notice
says what was saved."""

import os
import pathlib

import vibez
from app import App

HELPER = pathlib.Path(os.environ["RV_BIN"]).with_name("fake-voice-sidecar")

(alice,) = vibez.people("alice")

with App(server=vibez.SERVER, RV_VOICE_BIN=str(HELPER)) as app:
    app.sign_in(alice.name, vibez.PASSWORD)
    app.click("button", "My account, settings and sign out")
    app.click("menu item", "Settings")
    for tab in app.until("the settings", lambda: app.find("page tab")):
        app.click("page tab", tab.name)
        app.until(f"the page {tab.name}", lambda: len(app.find("label", tab.name)) > 1)
        app.named(tab.name)
    app.click("page tab", "Voice")
    app.click("button", "Copy call report")
    app.wait("label", "No Teams call to report")
    app.click("page tab", "Message actions")
    app.click("combo box", "Translation")
    app.click("list item", "LibreTranslate")
    app.wait("entry", "HTTPS base URL")
    app.click("button", "Add action")
    app.wait("label", "API key", which=1)
    app.wait("password text", "API key", which=1)
    app.click("page tab", "My account")
    for shown in 1, 2:
        app.click("button", "My profile")
        app.click("button", "Save")
        app.until("the notice", lambda: len(app.find("label", "Saved")) == shown)
    app.key("escape")
    app.gone("dialog")
