"""Every page of the server administration opens."""

import vibez
from app import App

with App(server=vibez.SERVER) as app:
    app.sign_in(vibez.ADMIN, vibez.PASSWORD)
    app.click("button", "My account, settings and sign out")
    app.click("menu item", "Server administration")
    for tab in app.until("the administration", lambda: app.find("page tab")):
        app.click("page tab", tab.name)
        app.until(f"the page {tab.name}", lambda: len(app.find("label", tab.name)) > 1)
        app.named(tab.name)
    app.key("escape")
    app.gone("dialog")
    app.click("button", "My account, settings and sign out")
    app.click("menu item", "Sign out")
    app.wait("entry", "Server address")
