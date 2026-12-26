"""People on a Vibez server, to give the app something to show. Each check
invites its own: a new server answers it like one that others used, and what
the server allows one person or one address a minute is not shared between checks."""

import json
import os
import secrets
import time
import urllib.error
import urllib.request
import uuid

SERVER = os.environ["RV_UI_SERVER"]
ADMIN = os.environ.get("RV_UI_ADMIN", "alice")
PASSWORD = os.environ["RV_UI_PASSWORD"]


def operation():
    return str(uuid.uuid4())


def people(*names, sign_in=True):
    """New accounts, signed in to the API unless only the app needs them."""
    admin, tag, invited = Person(ADMIN), operation()[:6], []
    admin.token = os.environ["RV_UI_ADMIN_TOKEN"]
    for name in names:
        token = secrets.token_hex(32)
        admin.call("admin/invitations", operation_id=operation(), hours=1, token=token)
        person = Person(f"{name}-{tag}")
        person.id = person.call("auth/invitations/accept", token=token, username=person.name, password=PASSWORD)["id"]
        if sign_in:
            person.sign_in()
        invited.append(person)
    return invited


class Person:
    def __init__(self, name):
        self.name = name
        self.token = None
        self.address = f"198.18.{secrets.randbelow(256)}.{secrets.randbelow(256)}"

    def sign_in(self):
        self.token = self.call("auth/login", username=self.name, password=PASSWORD)["token"]

    def sign_out(self):
        self.call("auth/logout", body=b"{}")

    def call(self, path, verb=None, body=None, kind="application/json", **fields):
        body = json.dumps(fields).encode() if fields else body
        asked = urllib.request.Request(f"{SERVER}/api/v1/{path}", body, method=verb or ("POST" if body else "GET"))
        asked.add_header("X-Forwarded-For", self.address)
        if body:
            asked.add_header("Content-Type", kind)
        if self.token:
            asked.add_header("Authorization", f"Bearer {self.token}")
        try:
            with urllib.request.urlopen(asked, timeout=20) as answer:
                said = answer.read()
        except urllib.error.HTTPError as error:
            if error.code == 429 and path.startswith("auth/"):
                time.sleep(20)
                return self.call(path, verb, body, kind)
            said = error.read()
            if b'"delivery_revalidate"' in said and (asked.method == "GET" or "operation_id" in fields):
                time.sleep(0.2)
                return self.call(path, verb, body, kind, **fields)
            raise AssertionError(f"{path}: {error.code} {said[:300]}") from None
        return json.loads(said) if said else None

    def room(self, name, *others):
        """A new private room with `others` in it."""
        room = self.call("rooms", operation_id=operation(), name=name, private=True, voice=False)["id"]
        for other in others:
            self.call(f"rooms/{room}/members/{other.id}", body=b"{}")
        return room

    def send(self, room, text, **more):
        return self.call(f"rooms/{room}/messages", operation_id=operation(), text=text, **more)

    def messages(self, room):
        return self.call(f"rooms/{room}/messages")["messages"]

    def edit(self, message, text):
        content = dict(kind="plain", markdown=text, mentions=[], quotes=[], files=[])
        fields = dict(operation_id=operation(), expected_revision=message["revision"], content=content)
        return self.call(f"messages/{message['id']}", "PATCH", **fields)
