"""Rocket.Chat email challenges with and without a code already sent."""

import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from app import App


class Rocket(BaseHTTPRequestHandler):
    def reply(self, http_status, **data):
        self.send_response(http_status)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(json.dumps(data).encode())

    def do_GET(self):
        if self.path == "/api/info":
            self.reply(200, version="8.5", success=True)
        elif self.path.startswith("/api/v1/settings.public"):
            self.reply(200, settings=[], success=True)
        else:
            self.reply(404)

    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/api/v1/login":
            codes.append(self.headers.get("X-2fa-Code"))
            method = "totp" if codes[-1] else "email"
            self.reply(401, status="error", error="totp-required", details={"method": method, "codeGenerated": generated})
        elif self.path == "/api/v1/users.2fa.sendEmailCode":
            requests.append(data)
            if len(requests) == len(expected) + 1:
                self.reply(400, success=False, error="Cannot send email")
            else:
                self.reply(200, success=True)
        else:
            self.reply(404)


with ThreadingHTTPServer(("127.0.0.1", 0), Rocket) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    for generated in (True, False):
        expected = [] if generated else [{"emailOrUsername": "alice"}]
        requests, codes = [], []
        with App(name=f"rocket-{generated}", server=f"http://127.0.0.1:{server.server_port}") as app:
            app.wait("status bar", containing="Rocket.Chat 8.5")
            app.click("entry", "Username or email")
            app.type("alice")
            app.click("password text", "Password")
            app.type("test")
            app.click("button", "Sign in")
            app.wait("button", "Resend code")
            app.wait("button", "Confirm")
            assert requests == expected, requests
            app.click("entry", "Code received by email")
            app.type("1234")
            app.click("button", "Resend code")
            app.wait("notification", containing="Cannot send email")
            app.click("button", "Resend code")
            app.wait("button", "Confirm")
            app.gone("notification", containing="Cannot send email")
            assert requests == expected + [{"emailOrUsername": "alice"}] * 2, requests
            app.click("button", "Confirm")
            app.wait("entry", "Authenticator app code")
            assert codes == [None, "1234"], codes
            assert not app.find("button", "Resend code")
