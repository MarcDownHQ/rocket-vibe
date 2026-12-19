from pathlib import Path
from evidence import run

NODE = True
PATHS = ("apps/web/",)
SCENE = "Web sign-in screen from the committed build with every API call refused"
WORKLOAD = "Web client startup to the sign-in form including Chromium launch and a static server"
SCRIPT = Path(__file__).with_name("scenes") / "signin.mjs"


def install():
    pass


def prepare(root):
    web = root / "apps/web"
    run("npm", "ci", "--no-audit", "--no-fund", "--ignore-scripts", cwd=web)
    run("npx", "playwright", "install", "--with-deps", "chromium", "--only-shell", cwd=web)
    return ["node", str(SCRIPT), str(root)]


def capture(root):
    run("node", str(SCRIPT), str(root), "--capture")
    return root / "signin.png"
