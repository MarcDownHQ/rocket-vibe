"""A click that creates an embedded frame stays in WebKit. A link goes to the browser."""

import json
import os
import pathlib
import select
import subprocess
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from app import BINARY, press

PAGE = b"""
<style>body{margin:0}button,a{display:block;width:380px;height:118px}</style>
<button onclick="let frame = document.createElement('iframe'); frame.src='/widget'; document.body.appendChild(frame)">Show frame</button>
<a href="/news">External link</a>
"""


class Site(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        if self.path == "/":
            self.wfile.write(PAGE)
        elif self.path == "/widget":
            loaded.set()


def receive(web):
    assert select.select([web.stdout], [], [], 15)[0], "no response from the web helper"
    return json.loads(web.stdout.readline())


helper = pathlib.Path(BINARY).with_name("rocket-vibe-web")
# Docker blocks WebKit's nested namespace. This child only loads the loopback fixture.
environment = os.environ | {"WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS": "1"}
with ThreadingHTTPServer(("127.0.0.1", 0), Site) as site:
    threading.Thread(target=site.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{site.server_port}/"
    for page in ("infomaniak", "slack"):
        loaded = threading.Event()
        with subprocess.Popen([helper], env=environment, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as web:
            try:
                order = {"do": "sign-in", "page": page, "url": url, "title": "Test"}
                print(json.dumps(order), file=web.stdin, flush=True)
                assert receive(web) == {"event": "loaded", "url": url}
                press("Test", 100, 88)
                assert loaded.wait(10), f"{page} did not load the frame"
                press("Test", 100, 180)
                assert receive(web) == {"event": "browse", "url": url + "news"}
                print('{"do":"close"}', file=web.stdin, flush=True)
                assert web.wait(timeout=10) == 0
            finally:
                web.kill()
