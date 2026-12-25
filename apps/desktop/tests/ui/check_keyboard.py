"""The mouse left alone: Tab, Enter and Escape reach the rooms and a thread."""

import subprocess

import vibez
from app import App

alice, bob = vibez.people("alice", "bob")
name = "Keyboard"
room = bob.room(name, alice)
bob.send(room, "a question")


def focused(app, role=None):
    return [item for item in app.items() if item.has("focused") and role in (None, item.role)]


def tab_to(app, role, wanted, key="tab", most=80):
    for _ in range(most):
        if [item for item in focused(app, role) if item.name == wanted]:
            return
        app.key(key)
    raise AssertionError(f"Tab never reached {role} {wanted!r}, last on {focused(app)}")


with App(server=vibez.SERVER) as app:
    app.sign_in(alice.name, vibez.PASSWORD)
    app.wait("button", name)
    tab_to(app, "button", name)
    app.key("enter")
    app.wait("label", "a question")

    app.click("entry", "Message")
    app.type("kept")
    app.key("tab")
    app.until("the field left", lambda: not focused(app, "entry"))
    app.key("shift+tab")
    app.until("the field back", lambda: focused(app, "entry"))
    app.key("ctrl+a", "backspace")

    app.act("a question", "Reply in thread")
    app.wait("label", "Thread")
    app.key("ctrl+k")
    app.wait("dialog")
    app.key("escape")
    app.gone("dialog")
    app.wait("label", "Thread")
    app.key("escape")
    app.gone("label", "Thread")
    app.wait("label", "a question")

    # Digits need Shift on a French keyboard: the keys right of 9 and of 0 are
    # 0 and = there, and zoom with Ctrl all the same.
    def height():
        return app.wait("label", "a question", which=-1).box.height

    subprocess.run(["setxkbmap", "fr"], check=True)
    usual = height()
    app.click("entry", "Message")
    app.key("ctrl+#21")
    app.until("larger text", lambda: height() > usual)
    app.key("ctrl+#19")
    app.until("the usual text", lambda: height() == usual)
