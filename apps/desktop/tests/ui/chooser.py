"""The desktop portal's file chooser, picking the files it was given: a program
of its own, since AT-SPI does not share a process with a D-Bus loop."""

import pathlib
import subprocess
import sys

CHOOSER = """
<node><interface name="org.freedesktop.portal.FileChooser">
  <property name="version" type="u" access="read"/>
  <method name="OpenFile">
    <arg type="s" direction="in"/><arg type="s" direction="in"/>
    <arg type="a{sv}" direction="in"/><arg type="o" direction="out"/>
  </method>
  <method name="SaveFile">
    <arg type="s" direction="in"/><arg type="s" direction="in"/>
    <arg type="a{sv}" direction="in"/><arg type="o" direction="out"/>
  </method>
</interface></node>
"""


class Chooser:
    """Answers "open" with `files` and "save" with a place in `folder`."""

    def __init__(self, folder, *files):
        command = [sys.executable, __file__, str(folder), *map(str, files)]
        self.process = subprocess.Popen(command, stdout=subprocess.PIPE, text=True)
        assert self.process.stdout.readline() == "ready\n"

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.process.terminate()
        self.process.wait()


def serve(folder, files):
    from gi.repository import Gio, GLib

    def answer(_bus, sender, _path, _interface, method, asked, call):
        options = asked.unpack()[2]
        caller = sender[1:].replace(".", "_")
        request = f"/org/freedesktop/portal/desktop/request/{caller}/{options['handle_token']}"
        call.return_value(GLib.Variant("(o)", (request,)))
        chosen = files if method == "OpenFile" else [folder / options.get("current_name", "saved")]
        uris = GLib.Variant("as", [file.as_uri() for file in chosen])
        said = GLib.Variant("(ua{sv})", (0, {"uris": uris}))
        bus.emit_signal(sender, request, "org.freedesktop.portal.Request", "Response", said)

    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    description = Gio.DBusNodeInfo.new_for_xml(CHOOSER).interfaces[0]
    version = GLib.Variant("u", 4)
    bus.register_object("/org/freedesktop/portal/desktop", description, answer, lambda *_: version, None)
    name = "org.freedesktop.portal.Desktop"
    ready = lambda *_: print("ready", flush=True)  # noqa: E731
    Gio.bus_own_name_on_connection(bus, name, Gio.BusNameOwnerFlags.REPLACE, ready, None)
    GLib.MainLoop().run()


if __name__ == "__main__":
    folder, *files = map(pathlib.Path, sys.argv[1:])
    serve(folder, files)
