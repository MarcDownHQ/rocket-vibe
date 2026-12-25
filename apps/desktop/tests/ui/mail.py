#!/usr/bin/env python3
"""The mailbox of the test server: takes what it sends, one file each, in the folder given.

The certificate and its key are the public ones of the server's own tests."""

import base64
import pathlib
import socketserver
import ssl
import sys
import tempfile

FIXTURES = pathlib.Path(__file__).resolve().parents[3] / "server/tests/fixtures"
BOX = pathlib.Path(sys.argv[1])


class Mail(socketserver.StreamRequestHandler):
    def say(self, line):
        self.wfile.write(line.encode() + b"\r\n")

    def handle(self):
        self.say("220 localhost")
        while line := self.rfile.readline().decode().strip():
            match line.split(maxsplit=1)[0].split(":")[0].upper():
                case "EHLO" | "HELO" | "MAIL" | "RCPT" | "RSET" | "NOOP":
                    self.say("250 OK")
                case "DATA":
                    self.say("354 Go on")
                    self.keep()
                    self.say("250 Kept")
                case "QUIT":
                    return self.say("221 Bye")
                case _:
                    self.say("500 Unknown")

    def keep(self):
        lines = []
        while (line := self.rfile.readline()) not in (b".\r\n", b""):
            lines.append(line.removeprefix(b".") if line.startswith(b"..") else line)
        with tempfile.NamedTemporaryFile(dir=BOX, delete=False) as mail:
            mail.write(b"".join(lines))
        file = pathlib.Path(mail.name)
        file.chmod(0o644)
        file.rename(file.with_suffix(".eml"))


class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = daemon_threads = True

    def get_request(self):
        plain, place = super().get_request()
        return secured.wrap_socket(plain, server_side=True, do_handshake_on_connect=False), place


key = base64.encodebytes((FIXTURES / "mail-key.der").read_bytes()).decode()
with tempfile.NamedTemporaryFile("w") as file:
    file.write(f"-----BEGIN PRIVATE KEY-----\n{key}-----END PRIVATE KEY-----\n")
    file.flush()
    secured = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    secured.load_cert_chain(FIXTURES / "mail-cert.pem", file.name)
Server(("127.0.0.1", 14653), Mail).serve_forever()
