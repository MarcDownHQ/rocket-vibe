#!/usr/bin/env bash
# Prints the UDID of the first iPhone simulator of the newest installed iOS runtime.
set -euo pipefail

xcrun simctl list devices available -j | node -e '
  const {devices} = JSON.parse(require("fs").readFileSync(0, "utf8"));
  const version = (runtime) => runtime.split("iOS-")[1].split("-").map(Number);
  const newestFirst = (a, b) => {
    const [x, y] = [version(a), version(b)];
    for (let i = 0; i < Math.max(x.length, y.length); i++) {
      if ((x[i] ?? 0) !== (y[i] ?? 0)) return (y[i] ?? 0) - (x[i] ?? 0);
    }
    return 0;
  };
  for (const runtime of Object.keys(devices).filter((r) => r.includes(".iOS-")).sort(newestFirst)) {
    const phone = devices[runtime].find((d) => d.name.startsWith("iPhone"));
    if (phone) { console.log(phone.udid); break; }
  }
'
