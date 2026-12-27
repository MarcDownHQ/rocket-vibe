"""Automatic translation only sends visible messages while enabled and shown."""

import base64
import json
import pathlib
import ssl
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import vibez
from app import App

fixtures = pathlib.Path(__file__).resolve().parents[3] / "server/tests/fixtures"
cert = fixtures / "mail-cert.pem"
requests = []


class Provider(BaseHTTPRequestHandler):
    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        requests.append((data["q"], data["target"]))
        text = {"bonjour": "hello", "merci": "thanks", "salut": "hi"}.get(data["q"], "unexpected")
        body = json.dumps({"translatedText": text, "detectedLanguage": {"language": "fr"}}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


key = base64.encodebytes((fixtures / "mail-key.der").read_bytes()).decode()
with tempfile.NamedTemporaryFile("w") as file:
    file.write(f"-----BEGIN PRIVATE KEY-----\n{key}-----END PRIVATE KEY-----\n")
    file.flush()
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert, file.name)


def close(app):
    app.key("escape")
    app.gone("dialog")


alice, bob = vibez.people("alice", "bob")
room = bob.room("Language", alice)
bob.send(room, "bonjour")
header = "Language, Room information"

with ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server, App(server=vibez.SERVER, SSL_CERT_FILE=str(cert)) as app:
    server.socket = context.wrap_socket(server.socket, server_side=True)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    app.sign_in(alice.name, vibez.PASSWORD)
    app.click("button", "Language")
    app.wait("label", "bonjour")
    app.click("button", "My account, settings and sign out")
    app.click("menu item", "Settings")
    app.click("page tab", "Message actions")
    app.click("combo box", "Translation")
    app.click("list item", "LibreTranslate")
    app.click("entry", "HTTPS base URL")
    app.type(f"https://127.0.0.1:{server.server_port}")
    app.click("button", "Save")
    app.wait("label", "Saved")
    close(app)

    app.click("button", header)
    app.click("button", "Set up…")
    app.wait("label", containing="The provider will receive all visible message text")
    app.click("entry", containing="Source language")
    app.type("fr")
    app.until("valid source", lambda: app.wait("button", "Enable").has("sensitive"))
    assert not requests, requests
    app.click("button", "Enable")
    app.wait("label", "fr → en · LibreTranslate")
    close(app)
    app.wait("label", "hello")

    app.click("button", header)
    app.click(name="Show translations", which=-1)
    app.wait("label", "Auto-translation is paused while hidden.")
    close(app)
    app.gone("label", "hello")
    bob.send(room, "merci")
    app.wait("label", "merci")
    app.click("button", header)
    app.wait("label", "Auto-translation is paused while hidden.")
    assert requests == [("bonjour", "en")], requests
    close(app)
    app.act("merci", "Show translations")
    app.wait("label", "hello")
    app.wait("label", "thanks")

    app.click("button", header)
    app.click("button", "Stop")
    app.wait("button", "Set up…")
    close(app)
    bob.send(room, "salut")
    app.wait("label", "salut")
    app.click("button", header)
    app.wait("button", "Set up…")
    assert requests == [("bonjour", "en"), ("merci", "en")], requests
    server.shutdown()
