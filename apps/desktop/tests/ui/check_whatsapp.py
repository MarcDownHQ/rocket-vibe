"""WhatsApp against a pretend phone: linked, a chat read and answered, someone found, unlinked."""
import os
import pathlib

import vibez
from app import App

HELPER = pathlib.Path(os.environ["RV_BIN"]).with_name("fake-whatsapp-sidecar")


with App(server=vibez.SERVER, RV_WHATSAPP_HELPER=str(HELPER), RV_FAKE_WHATSAPP_SCAN_MS="8000", RV_SMOKE_WHATSAPP="1") as app:
    app.wait("check box", "Forgot password")
    for _ in range(9):
        app.click("button", "🦄")
    app.wait("button", "Hide experimental integrations")
    app.click("combo box", "Server type")
    app.click("list item", "WhatsApp")
    app.wait("image", "Scan the QR code from WhatsApp")
    app.click("button", "Link with a phone number")
    app.click("entry", "Link with a phone number")
    app.type("33612345678")
    app.key("enter")
    app.wait(containing="RVWA")

    app.wait("button", "Les amis")
    app.gone("dialog")
    app.wait("label", "2")
    app.wait("button", "Archived")
    assert not app.find("label", "Archived message")
    app.click("button", "Archived")
    app.wait("label", "Archived message")
    assert not app.find("label", "3")
    app.click("button", "Archived")
    app.gone("label", "Archived message")
    assert not app.find("button", "Offline, click to reconnect")
    app.click("button", "Alice Martin")
    app.wait("label", "Bonjour ! On se retrouve ce soir ?", which=1)
    app.wait("button", ":heart: 1")
    app.wait("button", "Image")
    app.wait("button", "Play")

    app.click("entry", "Message")
    app.type("tonight then")
    app.key("enter")
    app.wait("label", "tonight then")
    app.wait("label", "Read")

    app.click("button", "Alice Martin, Room information")
    app.wait("label", "Au soleil")
    app.key("escape")
    app.gone("dialog")

    app.click("button", "Alice Martin", button="b3c")
    app.click("menu item", "Remove from favorites")
    app.gone("button", "Favorites")

    app.click("button", "New conversation")
    app.click("menu item", "New message")
    app.click("entry", "Search people or channels")
    app.type("bob")
    app.click("button", "Bob")
    app.wait("button", "Bob, Room information")

    app.click("button", "My account, settings and sign out")
    app.click(name="Unlink WhatsApp")
    app.wait("entry", "Server address")
