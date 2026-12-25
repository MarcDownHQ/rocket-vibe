"""An address verified by a mailed code, then used to sign in and to choose a new password."""
import os
import pathlib
import re

import vibez
from app import App

(alice,) = vibez.people("alice")
ADDRESS = f"{alice.name}@example.test"
BOX = pathlib.Path(os.environ["RV_UI_MAIL"])


def mails():
    mails = [file.read_text() for file in BOX.glob("*.eml")]
    return [re.search(r"Code: (\S+)", mail).group(1) for mail in mails if f"To: {ADDRESS}" in mail]


def mailed(app, ask):
    """The code of the mail that `ask` sends."""
    known = mails()
    app.click("button", ask)
    return app.until("a mail", lambda: [code for code in mails() if code not in known])[0]


def security(app):
    app.click("button", "My account, settings and sign out")
    app.click("menu item", "Settings")
    app.click("page tab", "Security")


def leave(app):
    app.click("button", "My account, settings and sign out")
    app.click(name="Sign out")
    app.wait("password text")


with App(server=vibez.SERVER) as app:
    app.sign_in(alice.name, vibez.PASSWORD)

    security(app)
    app.click("entry", "New email address")
    app.type(ADDRESS)
    code = mailed(app, "Send a verification code")
    app.click("password text", "Email code (8 digits)")
    app.type("00000000")
    app.click("button", "Verify this address")
    app.wait("label", "Code rejected or verification expired. Refresh to resume.")
    app.click("password text", "Email code (8 digits)")
    app.key("ctrl+a")
    app.type(code)
    app.click("button", "Verify this address")
    app.wait("label", "The address has been verified.")
    app.click("button", "Done")
    app.click("button", "Enable email codes")
    app.wait("button", "Cancel")
    app.click("button", "Enable email codes", which=-1)
    app.wait("label", "Email codes enabled")
    app.key("escape")
    app.gone("dialog")

    leave(app)
    app.click("password text")
    app.type(vibez.PASSWORD)
    app.enter("button", "Send code")
    code = mailed(app, "Send code")
    app.click("entry", "Code received by email")
    app.type(code)
    app.click("button", "Confirm")
    app.wait("button", "New conversation")

    leave(app)
    app.click("check box", "Forgot password")
    code = mailed(app, "Request a code by email")
    app.click("password text", "New password")
    app.type(vibez.PASSWORD + "-changed")
    app.click("password text", "Recovery code")
    app.type(code)
    app.click("button", "Reset password and sign in")
    app.wait("button", "Send code")
    app.wait("label", "This account is protected by a code sent via email.")
