import sys
from zipfile import ZipFile

with ZipFile(sys.argv[1]) as bundle:
    manifest = bundle.read("base/manifest/AndroidManifest.xml")
    for marker in (b"REQUEST_INSTALL_PACKAGES", b"com.rocketvibe.updater."):
        if marker in manifest:
            sys.exit(f"Play manifest contains {marker.decode()}")
    for path in bundle.namelist():
        if path.endswith(".dex") and b"Lcom/rocketvibe/updater/" in bundle.read(path):
            sys.exit(f"Play bundle contains the APK updater in {path}")
    for abi in ("arm64-v8a", "x86_64"):
        if f"base/lib/{abi}/libreactnative.so" not in bundle.namelist():
            sys.exit(f"Play bundle lacks React Native for {abi}")
