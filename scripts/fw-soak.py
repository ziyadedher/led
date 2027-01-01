#!/usr/bin/env python3
"""Show every scene on a real panel and report speed, memory and restarts.

    scripts/fw-soak.py PANEL [--only sky,fx] [--dwell SECONDS] [--port /dev/ttyACM1]

Drives the panel through the dashboard's database, like a person would, and
reads the firmware's log over USB (the lines come from firmware/src/stats.rs).
Puts the panel's scene back at the end. Exits 1 if the board restarted or a
scene never showed.
"""

import argparse
import datetime
import glob
import json
import os
import pathlib
import re
import select
import sys
import termios
import time
import tty
import urllib.parse
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
SCENES = [(m, {}) for m in (
    "text clock pong tetris aquarium city plasma fire lava warp starfield rain "
    "fireworks life sand swarm maze shapes physarum fluid rd").split()]
SCENES += [("sort", {"style": s}) for s in ("Bars", "Wheel")]
SCENES += [("sky", {"face": f}) for f in ("Moon", "Sun", "Terminator")]
SCENES += [("fx", {"effect": e}) for e in (
    "Tunnel Rotozoom Twister Copper Moire Kefrens Julia Chladni Aurora BlackHole").split()]
SCENE = re.compile(r"scene (\w+): (\d+) fps, render ([\d.]+) ms avg ([\d.]+) max, encode ([\d.]+) ms")
MEMORY = re.compile(r"memory: (\d+) free, (\d+) lowest, (\d+) largest block; unused stack: (.*)")
TIMEOUT_S = 20


class Panel:
    def __init__(self, name):
        env = dict(re.findall(r"^NEXT_PUBLIC_(SUPABASE_\w+)=[\"']?([^\"'\n]+)",
                              (ROOT / "dash/.env.local").read_text(), re.M))
        self.url = f"{env['SUPABASE_URL']}/rest/v1/panels?name=eq.{urllib.parse.quote(name)}"
        key = env["SUPABASE_ANON_KEY"]
        self.headers = {"apikey": key, "Authorization": f"Bearer {key}", "Content-Type": "application/json"}

    def request(self, method, url, body=None):
        data = None if body is None else json.dumps(body).encode()
        for attempt in range(3):
            try:
                req = urllib.request.Request(url, data, self.headers, method=method)
                with urllib.request.urlopen(req, timeout=10) as r:
                    return json.loads(r.read() or "null")
            except OSError:
                if attempt == 2:
                    raise
                time.sleep(1)

    def scene(self):
        rows = self.request("GET", self.url + "&select=mode,mode_config")
        if not rows:
            sys.exit("no such panel")
        return rows[0]["mode"], rows[0]["mode_config"]

    def show(self, mode, config):
        now = datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="milliseconds")
        self.request("PATCH", self.url, {"mode": mode, "mode_config": config, "last_updated": now})


class Log:
    def __init__(self, port):
        self.fd = os.open(port, os.O_RDWR | os.O_NOCTTY | os.O_NONBLOCK)
        tty.setraw(self.fd)
        attrs = termios.tcgetattr(self.fd)
        attrs[2] &= ~termios.HUPCL  # don't reset the board when we close
        termios.tcsetattr(self.fd, termios.TCSANOW, attrs)
        self.buf = b""
        self.restarts = 0
        self.trouble = []

    def lines(self, seconds):
        """Yield log lines for up to `seconds`."""
        end = time.monotonic() + seconds
        while (left := end - time.monotonic()) > 0:
            if not select.select([self.fd], [], [], left)[0]:
                return
            self.buf += os.read(self.fd, 4096).replace(b"\0", b"")
            *done, self.buf = self.buf.split(b"\n")
            for raw in done:
                line = raw.decode(errors="replace").strip()
                if "Calling app_main" in line:
                    self.restarts += 1
                if re.search(r"Guru|allocation of|abort\(\)|Failed to allocate|stack overflow", line):
                    self.trouble.append(line)
                yield line


def main():
    args = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    args.add_argument("panel")
    args.add_argument("--dwell", type=float, default=2, help="seconds on each scene (default 2)")
    args.add_argument("--only", help="comma-separated modes, e.g. sky,fx")
    args.add_argument("--port", default=next(iter(glob.glob("/dev/serial/by-id/*Espressif*")), None))
    args = args.parse_args()
    if not args.port:
        sys.exit("no ESP32 found on USB; pass --port")

    scenes = [s for s in SCENES if not args.only or s[0] in args.only.split(",")]
    if not scenes:
        sys.exit("no such scene")

    panel, log = Panel(args.panel), Log(args.port)
    before = panel.scene()
    missing, lowest, block, stacks = [], None, None, ""
    print(f"{'scene':18} {'fps':>4} {'render avg/max ms':>18} {'encode ms':>10}")
    try:
        panel.show(*scenes[0])
        for _ in log.lines(3):  # drop whatever was showing before
            pass
        # The firmware reports a scene when the next one replaces it.
        for i, (mode, config) in enumerate(scenes):
            label = " ".join([mode, *config.values()])
            time.sleep(args.dwell)
            nxt = scenes[i + 1] if i + 1 < len(scenes) else ("test", {})
            panel.show(*nxt)
            seen = False
            for line in log.lines(TIMEOUT_S):
                if (m := SCENE.search(line)) and m[1] == mode:
                    print(f"{label:18} {m[2]:>4} {m[3]:>9} / {m[4]:>6} {m[5]:>10}", flush=True)
                    seen = True
                if seen and (m := MEMORY.search(line)):
                    lowest, block = int(m[2]), min(block or 1 << 30, int(m[3]))
                    stacks = m[4]
                    break
            if not seen:
                missing.append(label)
                print(f"{label:18}  not seen", flush=True)
    finally:
        panel.show(*before)
    print(f"\nrestarts: {log.restarts}; lowest free memory: {lowest}; smallest largest-block: {block}")
    print(f"unused stack: {stacks}")
    for line in log.trouble:
        print("  " + line)
    sys.exit(1 if log.restarts or missing else 0)


if __name__ == "__main__":
    main()
