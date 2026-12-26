"""Drives the desktop app the way a screen reader and a mouse do: what is on
screen is read over AT-SPI, clicks and keys are real ones. The app needs no
special build. `run.py` prepares the session and the screen."""

import os
import pathlib
import subprocess
import tempfile
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, Gio, GLib  # noqa: E402

import x11  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parents[2]
BINARY = os.environ.get("RV_BIN", str(ROOT / "target/debug/rocket-vibe"))
KEYS = {"enter": 0xFF0D, "escape": 0xFF1B, "tab": 0xFF09, "backspace": 0xFF08, "up": 0xFF52, "down": 0xFF54}
HELD = {"ctrl": 0xFFE3, "shift": 0xFFE1, "alt": 0xFFE9}
# A page of tabs, and a page alone.
SCROLLS = ("scroll pane", "panel")


class Failed(AssertionError):
    pass


class Moved(Failed):
    """What was found is no longer there: look again."""


def picture(file):
    subprocess.run(["import", "-window", "root", str(file)], check=True)


def unlock_keyring():
    subprocess.run(
        ["gnome-keyring-daemon", "--unlock", "--components=secrets"],
        input=b"\n", stdout=subprocess.DEVNULL, check=True, timeout=10,
    )
    subprocess.run(["gdbus", "wait", "--session", "--timeout", "5", "org.freedesktop.secrets"], check=True)


def announce_reader():
    """Apps publish what they show only while a screen reader may be there."""
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    enabled = GLib.Variant("(ssv)", ("org.a11y.Status", "IsEnabled", GLib.Variant("b", True)))
    bus.call_sync(
        "org.a11y.Bus", "/org/a11y/bus", "org.freedesktop.DBus.Properties", "Set",
        enabled, None, Gio.DBusCallFlags.NONE, 10_000,
    )  # fmt: skip


class Item:
    """One element on screen, as it was when read."""

    def __init__(self, node, window=None, pane=None):
        self.node = node
        self.window = window
        self.pane = pane
        self.role = node.get_role_name()
        self.name = node.get_name() or ""

    def __repr__(self):
        return f"{self.role} {self.name!r}"

    @property
    def text(self):
        if self.node.get_text_iface() is None:
            return ""
        return Atspi.Text.get_text(self.node, 0, -1)

    @property
    def box(self):
        return Atspi.Component.get_extents(self.node, Atspi.CoordType.WINDOW)

    def has(self, state):
        return self.node.get_state_set().contains(getattr(Atspi.StateType, state.upper()))

    def point(self, button="b1c"):
        box, before = self.box, None
        while before is None or (box.x, box.y) != (before.x, before.y):
            time.sleep(0.15)
            box, before = self.box, box
        if box.width <= 0 or box.height <= 0:
            raise Moved(f"{self} is not on screen")
        if self.pane and (turn := self.hidden(box)):
            pane = self.pane.box
            press(self.window, pane.x + pane.width // 2, pane.y + pane.height // 2, turn)
            raise Moved(f"{self} is out of view")
        press(self.window, box.x + box.width // 2, box.y + box.height // 2, button)

    def hidden(self, box):
        """Which way to turn the wheel to see its middle."""
        pane, middle = self.pane.box, box.y + box.height // 2
        return "b4c" if middle < pane.y else "b5c" if middle > pane.y + pane.height else None


def press(title, x, y, button="b1c"):
    """Presses at a point of a window, which the click brings the keys to."""
    places = [place for name, *place in x11.windows() if name == title]
    if not places:
        raise Moved(f"no window {title!r}")
    window, left, top = places[-1]
    x11.focus(window)
    Atspi.generate_mouse_event(left + x, top + y, button)


def items(node, window=None, found=None, pane=None):
    found = [] if found is None else found
    try:
        node.clear_cache_single()
        item = Item(node, window, pane)
        found.append(item)
        if item.role == "frame":
            window = item.name
        if item.role in SCROLLS:
            pane = item
        for index in range(node.get_child_count()):
            if child := node.get_child_at_index(index):
                items(child, window, found, pane)
    except GLib.Error:
        pass
    return found


class App:
    def __init__(self, name="app", server=None, **variables):
        self.home = pathlib.Path(os.environ["RV_UI_HOME"], name)
        folders = {kind: self.home / kind.lower() for kind in ("CONFIG", "DATA", "CACHE", "STATE")}
        settings = folders["CONFIG"] / "rocket-vibe-rs"
        for folder in [*folders.values(), settings]:
            folder.mkdir(parents=True, exist_ok=True)
        (settings / "no-update-check").touch()
        if server:
            (settings / "last-server").write_text(server)
        self.log = self.home / "app.log"
        homes = {f"XDG_{kind}_HOME": str(folder) for kind, folder in folders.items()}
        unlock_keyring()
        announce_reader()
        with open(self.log, "a") as log:
            self.process = subprocess.Popen([BINARY], env=os.environ | homes | variables, stdout=log, stderr=log, start_new_session=True)

    def __enter__(self):
        return self

    def __exit__(self, kind, *_):
        if kind:
            self.explain()
        self.close()

    def finished(self, seconds=60):
        """What it said, once a run that ends by itself has passed."""
        code = self.process.wait(seconds)
        said = self.log.read_text()
        if code or "panicked" in said:
            raise Failed(f"ended with {code}")
        return said

    def explain(self):
        shots = pathlib.Path(os.environ.get("RV_UI_SHOTS", tempfile.gettempdir()))
        shots.mkdir(parents=True, exist_ok=True)
        file = shots / f"failed-{self.process.pid}.png"
        picture(file)
        print(f"screen: {file}")
        print("".join(f"  {item}{' (focused)' * item.has('focused')}\n" for item in self.items()))
        print("".join(self.log.read_text().splitlines(keepends=True)[-20:]))

    def close(self):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(10)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()

    def owns(self, pid):
        try:
            return os.getsid(pid) == self.process.pid
        except ProcessLookupError:
            return False

    def items(self):
        desktop = Atspi.get_desktop(0)
        desktop.clear_cache_single()
        for index in range(desktop.get_child_count()):
            node = desktop.get_child_at_index(index)
            if node and self.owns(node.get_process_id()):
                return items(node)
        return []

    def find(self, role=None, name=None, containing=None):
        return [
            item
            for item in self.items()
            if (role is None or item.role == role)
            and (name is None or item.name == name)
            and (containing is None or containing in item.name)
        ]

    def until(self, what, test, seconds=20):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            if self.process.poll() is not None:
                raise Failed(f"the app ended with {self.process.returncode} before {what}")
            if found := test():
                return found
            time.sleep(0.1)
        raise Failed(f"no {what} after {seconds} s")

    def wait(self, role=None, name=None, containing=None, seconds=20, which=0):
        what = " ".join(str(part) for part in (role, name, containing) if part)
        return self.until(what, lambda: self.find(role, name, containing)[which:], seconds)[0]

    def gone(self, role=None, name=None, containing=None, seconds=20):
        what = " ".join(str(part) for part in (role, name, containing) if part)
        self.until(f"end of {what}", lambda: not self.find(role, name, containing), seconds)

    def click(self, role=None, name=None, containing=None, button="b1c", which=0, seconds=20):
        end = time.monotonic() + seconds
        while True:
            try:
                return self.wait(role, name, containing, seconds, which).point(button)
            except (GLib.Error, Moved):
                if time.monotonic() > end:
                    raise

    def away(self):
        """Clicks near the left edge of the window, outside any dialog or menu."""
        press(self.wait("frame").name, 16, 500)

    def sign_in(self, name, password):
        self.wait("status bar", containing="Vibez", seconds=30)
        self.click("entry", "Username or email")
        self.type(name)
        self.click("password text", "Password")
        self.type(password)
        self.enter()

    def enter(self, role="button", name="New conversation", containing=None):
        """Presses Sign in, for the room list or another answer. The server
        counts the sign-ins of all checks together, since they come from one
        address: it can ask to wait."""

        def entered():
            if self.find("notification", containing="Too many attempts"):
                time.sleep(20)
                self.click("button", "Sign in")
            return self.find(role, name, containing)

        self.click("button", "Sign in")
        self.until(f"{role} {name or containing} after signing in", entered, 120)

    def named(self, page):
        """Everything to press or fill in says what it is, a number's field
        through the spin button around it."""
        mute = [item for role in ("button", "entry", "password text", "check box") for item in self.find(role, "")]
        mute = [item for item in mute if item.node.get_parent().get_role_name() != "spin button"]
        assert not mute, f"{page}: {[item.role for item in mute]} without a name"

    def scroll(self, role, name, until, up=False, seconds=60):
        """Turns the wheel over an element until something is on screen."""
        self.click(role, name, button="abs", which=-1)
        button = "b4c" if up else "b5c"

        def turned():
            for _ in range(5):
                Atspi.generate_mouse_event(-1, -1, button)
            return until()

        self.until("the end of scrolling", turned, seconds)

    def act(self, message, action):
        """Picks an action in a message's menu. The room list shows its text too, before."""
        self.click("label", message, button="b3c", which=-1)
        self.click("menu item", action)

    def type(self, text):
        Atspi.generate_keyboard_event(0, text, Atspi.KeySynthType.STRING)

    def key(self, *chords):
        for chord in chords:
            *held, key = chord.split("+")
            for one in held:
                Atspi.generate_keyboard_event(x11.code(HELD[one]), None, Atspi.KeySynthType.PRESS)
            if key.startswith("#"):
                Atspi.generate_keyboard_event(int(key[1:]), None, Atspi.KeySynthType.PRESSRELEASE)
            else:
                Atspi.generate_keyboard_event(KEYS.get(key) or ord(key), None, Atspi.KeySynthType.SYM)
            for one in reversed(held):
                Atspi.generate_keyboard_event(x11.code(HELD[one]), None, Atspi.KeySynthType.RELEASE)
