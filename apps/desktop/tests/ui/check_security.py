"""Two-step sign-in: set up, asked for, replaced by a backup code, turned off."""

import base64
import hashlib
import hmac
import time

import vibez
from app import App

(alice,) = vibez.people("alice", sign_in=False)


def code(secret, later=0):
    """What an authenticator app shows for a setup key (RFC 6238)."""
    key = base64.b32decode(secret + "=" * (-len(secret) % 8))
    digest = hmac.new(key, (int(time.time()) // 30 + later).to_bytes(8, "big"), hashlib.sha1).digest()
    at = digest[-1] & 15
    return f"{(int.from_bytes(digest[at : at + 4], 'big') & 0x7FFFFFFF) % 1_000_000:06}"


def security(app):
    app.click("button", "My account, settings and sign out")
    app.click("menu item", "Settings")
    app.click("page tab", "Security")


def leave(app):
    app.key("escape")
    app.gone("dialog")
    app.click("button", "My account, settings and sign out")
    app.click(name="Sign out")
    app.click("password text")
    app.type(vibez.PASSWORD)
    app.enter("combo box", "Magic verification")


def put_away(app):
    """Turning it on renews the connection: until then the app says to try again."""
    if app.find("button", "I have saved my codes"):
        app.click("button", "I have saved my codes")
        time.sleep(1)
    return not app.find("button", "Copy backup codes")


def is_key(item):
    return item.role == "label" and len(item.name) == 32 and item.name.isalnum() and item.name.isupper()


with App(server=vibez.SERVER) as app:
    app.sign_in(alice.name, vibez.PASSWORD)
    security(app)
    app.click("button", "Set up an authenticator app")
    secret = app.until("the setup key", lambda: [item.name for item in app.items() if is_key(item)])[0]
    app.click("entry", "Authenticator app code")
    app.type("000000")
    app.click("button", "Enable two-factor authentication")
    app.until("the wrong code cleared", lambda: app.wait("entry", "Authenticator app code").text == "")
    assert not app.find("button", "Copy backup codes")
    app.click("entry", "Authenticator app code")
    app.type(code(secret))
    app.click("button", "Enable two-factor authentication")
    app.wait("label", "Two-factor authentication enabled")
    listed = lambda: [item.name for item in app.find("label") if item.name.count("\n") == 9]
    backups = app.until("the backup codes", listed)[0].split("\n")
    app.until("the codes put away", lambda: put_away(app))

    leave(app)
    app.click("entry", "Authenticator app code")
    app.type("000000")
    app.key("enter")
    app.wait("notification", "Code rejected. Try again.")
    app.click("entry", "Authenticator app code")
    app.type(code(secret, later=1))
    app.click("button", "Confirm")
    app.wait("button", "New conversation")

    leave(app)
    app.click("combo box", "Magic verification")
    app.click("list item", "Backup code")
    app.click("password text", "Backup code")
    app.type(backups[0])
    app.click("button", "Confirm")
    app.wait("button", "New conversation")

    security(app)
    app.wait("label", "9 backup codes remaining")
    app.click("button", "Disable authenticator app")
    app.click("button", "Cancel")
    app.wait("label", "Two-factor authentication enabled")
    app.click("button", "Disable authenticator app")
    app.wait("button", "Cancel")
    app.click("button", "Disable authenticator app", which=-1)
    app.wait("label", "Two-factor authentication disabled")
