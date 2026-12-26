#!/usr/bin/env python3
"""Runs UI checks, each in a D-Bus session and on an X11 screen of its own:

    tests/ui/run.py [-j N] [CHECK...]
    tests/ui/run.py --serve

RV_BIN names the app, RV_UI_SHOTS the folder for the pictures of failures,
RV_UI_SERVER a Vibez server, RV_UI_ADMIN one of its administrators (alice) and
RV_UI_PASSWORD their password, which the people the checks invite get too,
RV_UI_MAIL the folder where mail.py keeps what that server sends.

--serve lets an agent drive the app instead (serve.py), and needs only RV_BIN.
"""

import argparse
import concurrent.futures
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parent
START = """
printf '\\n' | gnome-keyring-daemon --unlock --components=secrets >/dev/null 2>&1
exec "$@"
"""


def run(name, size, token="", serve=False):
    home = tempfile.mkdtemp(prefix="rv-ui-")
    ready, told = os.pipe()
    screen = subprocess.Popen(
        ["Xvfb", "-displayfd", str(told), "-screen", "0", f"{size}x24", "-nolisten", "tcp"],
        pass_fds=[told],
        stderr=subprocess.DEVNULL,
    )
    os.close(told)
    with os.fdopen(ready) as display:
        number = display.readline().strip()
    ours = ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DBUS_SESSION_BUS_ADDRESS", "AT_SPI_BUS_ADDRESS")
    environment = {key: value for key, value in os.environ.items() if key not in ours}
    runtime = pathlib.Path(home, "run")
    runtime.mkdir(mode=0o700)
    folders = {f"XDG_{kind}_HOME": str(pathlib.Path(home, kind.lower())) for kind in ("CONFIG", "DATA", "CACHE", "STATE")}
    environment |= folders | {
        "HOME": home,
        "DISPLAY": f":{number}",
        "XDG_SESSION_TYPE": "x11",
        "XDG_RUNTIME_DIR": str(runtime),
        "ATSPI_DBUS_IMPLEMENTATION": "dbus-daemon",
        "GTK_A11Y": "atspi",
        "RV_UI_HOME": home,
        "RV_UI_ADMIN_TOKEN": token,
        "LANG": "C.UTF-8",
        "PYTHONPATH": str(HERE),
        "PYTHONFAULTHANDLER": "1",
    }
    check = ["dbus-run-session", "--", "sh", "-c", START, "sh", sys.executable, str(HERE / f"{name}.py")]
    began = time.monotonic()
    try:
        if serve:
            # The services the session starts write on its output.
            replies = os.dup(sys.stdout.fileno())
            environment["RV_UI_REPLIES"] = str(replies)
            return subprocess.run(check, env=environment, stdout=sys.stderr, pass_fds=[replies]).returncode
        done = subprocess.run(
            check, env=environment, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=300
        )
        return done.returncode == 0, time.monotonic() - began, done.stdout
    except subprocess.TimeoutExpired as late:
        return False, time.monotonic() - began, (late.stdout or b"").decode(errors="replace") + "\ntoo slow"
    finally:
        screen.terminate()
        screen.wait()
        shutil.rmtree(home, ignore_errors=True)


def main():
    options = argparse.ArgumentParser()
    options.add_argument("-j", "--jobs", type=int, default=2)
    options.add_argument("--size", default="1280x900")
    options.add_argument("--serve", action="store_true")
    options.add_argument("checks", nargs="*")
    options = options.parse_args()
    if options.serve:
        sys.exit(run("serve", options.size, serve=True))
    import vibez

    checks = options.checks or sorted(file.stem for file in HERE.glob("check_*.py"))
    failed = 0
    administrator = vibez.Person(vibez.ADMIN)
    administrator.sign_in()
    with concurrent.futures.ThreadPoolExecutor(options.jobs) as pool:
        done = pool.map(lambda name: run(name, options.size, administrator.token), checks)
        for name, (passed, seconds, said) in zip(checks, done):
            print(f"{'ok    ' if passed else 'FAILED'} {name} ({seconds:.0f} s)", flush=True)
            if not passed:
                failed += 1
                print(said)
    administrator.sign_out()
    sys.exit(1 if failed else 0)


main()
