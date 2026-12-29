"""A server address that can go dead or silent and come back."""

import socket
import threading
import urllib.parse


class Relay:
    def __init__(self, server):
        target = urllib.parse.urlsplit(server)
        self.target = (target.hostname, target.port)
        self.up = True
        self.live = threading.Event()
        self.live.set()
        self.open = set()
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.address = f"http://127.0.0.1:{self.listener.getsockname()[1]}"
        threading.Thread(target=self.accept, daemon=True).start()

    def accept(self):
        while True:
            client, _ = self.listener.accept()
            if not self.up:
                client.close()
                continue
            server = socket.create_connection(self.target)
            self.open |= {client, server}
            for source, sink in ((client, server), (server, client)):
                threading.Thread(target=self.carry, args=(source, sink), daemon=True).start()

    def carry(self, source, sink):
        events = False
        try:
            while data := source.recv(65536):
                events = events or data.startswith(b"HTTP/1.1 101 ")
                if events:
                    self.live.wait()
                sink.sendall(data)
        except OSError:
            pass
        for end in (source, sink):
            self.open.discard(end)
            end.close()

    def cut(self):
        self.up = False
        for end in list(self.open):
            try:
                end.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    def restore(self):
        self.up = True

    def hush(self):
        """What the server announces waits; it still answers what it is asked."""
        self.live.clear()

    def speak(self):
        self.live.set()
