"""Where the windows are, which neither toolkit tells a screen reader."""

import ctypes
import ctypes.util

XID = ctypes.c_ulong
x11 = ctypes.CDLL(ctypes.util.find_library("X11"))
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
x11.XDefaultRootWindow.restype = XID
x11.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
x11.XInternAtom.restype = XID
x11.XFree.argtypes = [ctypes.c_void_p]
x11.XQueryTree.argtypes = [ctypes.c_void_p, XID] + [ctypes.c_void_p] * 4
x11.XGetGeometry.argtypes = [ctypes.c_void_p, XID] + [ctypes.c_void_p] * 7
x11.XGetWindowProperty.argtypes = [
    *(ctypes.c_void_p, XID, XID, ctypes.c_long, ctypes.c_long, ctypes.c_int, XID),
    *[ctypes.c_void_p] * 5,
]
IGNORE = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)(lambda *_: 0)
x11.XSetErrorHandler(IGNORE)
display = x11.XOpenDisplay(None)


def title(window):
    kind, form, count, left, data = XID(), ctypes.c_int(), XID(), XID(), ctypes.c_void_p()
    out = [ctypes.byref(one) for one in (kind, form, count, left, data)]
    name = x11.XInternAtom(display, b"_NET_WM_NAME", 0)
    if x11.XGetWindowProperty(display, window, name, 0, 1024, 0, 0, *out) or not data:
        return None
    said = ctypes.string_at(data, count.value).decode()
    x11.XFree(data)
    return said


def windows():
    """Title, id and place of the top-level windows, the topmost last."""
    root, parent, children, count = XID(), XID(), ctypes.POINTER(XID)(), ctypes.c_uint()
    out = [ctypes.byref(one) for one in (root, parent, children, count)]
    x11.XQueryTree(display, x11.XDefaultRootWindow(display), *out)
    found = []
    for window in children[: count.value]:
        left, top = ctypes.c_int(), ctypes.c_int()
        size = [ctypes.c_uint() for _ in range(4)]
        out = [ctypes.byref(one) for one in (root, left, top, *size)]
        if (name := title(window)) is not None and x11.XGetGeometry(display, window, *out):
            found.append((name, window, left.value, top.value))
    if children:
        x11.XFree(children)
    return found


x11.XSetInputFocus.argtypes = [ctypes.c_void_p, XID, ctypes.c_int, ctypes.c_ulong]
x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]


def focus(window):
    """What a window manager does on a click: there is none here."""
    x11.XSetInputFocus(display, window, 1, 0)
    x11.XSync(display, 0)


x11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, XID]


def code(symbol):
    return x11.XKeysymToKeycode(display, symbol) & 0xFF
