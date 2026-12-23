#!/usr/bin/env python3
"""End-to-end test of the Mac app, with no trackpad needed.

    swiftc -O tools/mac-events.swift -o /tmp/mac-events
    python3 tools/mac-e2e.py target/release/margin /tmp/mac-events [part of a test's name]

`margin --replay` plays finger movements through the real program. The helper listens to the events
that come out and makes the clicks and pointer movements a trackpad would make. It uses a private home
folder, so it never touches your settings, but it does press keys and move the pointer: don't use the
Mac while it runs.

The terminal needs the Accessibility permission. Without it only the gestures are checked, not the
events, and the script says so.
"""
import json, os, queue, subprocess, sys, tempfile, threading, time

MARGIN, EVENTS = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
ONLY = sys.argv[3] if len(sys.argv) > 3 else ""
CMD, SHIFT, CTRL = 0x100000, 0x20000, 0x40000
fails = 0
all_logs = []


def check(name, ok, detail=""):
    global fails
    fails += not ok
    print(("PASS  " if ok else "FAIL  ") + name + ("" if ok else f"\n      {detail}"), flush=True)


class Program:
    """A running program whose output lines are collected."""

    def __init__(self, args, **kw):
        self.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, **kw)
        self.lines, self.new = [], queue.Queue()
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in self.p.stdout:
            self.lines.append(line.rstrip())
            self.new.put(line.rstrip())
        self.new.put(None)

    def wait_for(self, text, timeout=8):
        end = time.time() + timeout
        while time.time() < end:
            try:
                line = self.new.get(timeout=0.2)
            except queue.Empty:
                continue
            if line is None:
                return None
            if text in line:
                return line
        return None

    def send(self, line):
        self.p.stdin.write(line + "\n")
        self.p.stdin.flush()


listener = Program([EVENTS])
ready = listener.wait_for("ready", 20)
live = ready == "ready true"
print(f"helper: {ready}")

# What macOS itself makes of one press, made by the helper: media keys can show up more than once.
copies = 1
if live:
    listener.send("media 16")
    listener.send(f"key 124 {CTRL | 0xA00000}")
    time.sleep(1)
    print(f"control: {listener.lines[1:]}")
    copies = listener.lines.count("special 16 fine false")
    check("the helper sees its own media key", copies > 0, listener.lines)

next_id = 0


def slide(x0, y0, x1, y1, steps=30, hold=0):
    """A finger lands at (x0,y0), moves to (x1,y1), optionally rests there, and lifts."""
    global next_id
    next_id += 1
    out = [f"8 {next_id},{x0 + (x1 - x0) * i / steps:.4f},{y0 + (y1 - y0) * i / steps:.4f}" for i in range(steps + 1)]
    return out + ([f"{hold} {next_id},{x1},{y1}"] if hold else []) + ["8"]


def press(x, y, times=1):
    global next_id
    out = []
    for _ in range(times):
        next_id += 1
        out += [f"60 {next_id},{x},{y}", "30 press", "40 release", "20"]
    return out


def margin(steps, settings=None, during=None):
    """Runs Margin on a recording. Returns its log and the events apps got."""
    home = tempfile.mkdtemp()
    folder = os.path.join(home, "Library/Application Support/Margin")
    os.makedirs(folder)
    if settings:
        with open(os.path.join(folder, "settings.json"), "w") as f:
            json.dump(settings, f)
    recording = os.path.join(home, "touches.txt")
    with open(recording, "w") as f:
        f.write("\n".join(steps) + "\n")
    first = len(listener.lines)
    m = Program([MARGIN, "--replay", recording], env={**os.environ, "HOME": home})
    if during:
        during(m)
    try:
        m.p.wait(20)
    except subprocess.TimeoutExpired:
        m.p.kill()
        check("Margin quits after the recording", False, "\n      ".join(m.lines[-20:]))
    time.sleep(0.3)
    all_logs.extend(m.lines)
    return m.lines, listener.lines[first:]


def effects(log):
    return [l.split("effect ", 1)[1] for l in log if "effect " in l]


def summary(log, events):
    return f"effects: {effects(log)}\n      events: {events}\n      log: {[l for l in log if 'frame n' not in l and 'effect' not in l]}" \
        f"\n      first and last fingers: {[l for l in log if 'frame n' in l][:3]} {[l for l in log if 'frame n' in l][-2:]}"


def both(name, steps, effect_ok, events_ok, settings=None):
    if ONLY not in name:
        return
    log, events = margin(steps, settings)
    check(name + ": gesture", effect_ok(effects(log)), summary(log, events))
    if live:
        check(name + ": events", events_ok([e for e in events if not e.startswith("app ")]), summary(log, events))


VOLUME_UP, VOLUME_DOWN, BRIGHT_UP, MUTE, PLAY, NEXT = 0, 1, 2, 7, 16, 17
special = lambda ev, code, fine: [e for e in ev if e == f"special {code} fine {'true' if fine else 'false'}"]

both("left edge up = louder", slide(0.01, 0.3, 0.02, 0.6),
     lambda fx: sum("vk: 175" in f for f in fx) >= 5 and not any("vk: 174" in f for f in fx),
     lambda ev: len(special(ev, VOLUME_UP, True)) >= 10)
both("left edge down = quieter", slide(0.01, 0.7, 0.02, 0.4),
     lambda fx: any("vk: 174" in f for f in fx), lambda ev: len(special(ev, VOLUME_DOWN, True)) >= 10)
both("right edge up = brighter", slide(0.99, 0.3, 0.98, 0.6),
     lambda fx: "BrightnessNudge(5)" in fx, lambda ev: len(special(ev, BRIGHT_UP, True)) >= 10)
both("top edge = app switcher, Command held until the finger lifts", slide(0.3, 0.99, 0.6, 0.98, hold=300),
     lambda fx: fx[0] == "Hold { vk: 91, up: false }" and fx[-1] == "Hold { vk: 91, up: true }" and any("Combo { vk: 9," in f for f in fx),
     lambda ev: f"modifiers {CMD}" in ev and f"key 48 flags {CMD}" in ev and ev[-1] == "modifiers 0")
both("top edge back = previous app", slide(0.7, 0.99, 0.4, 0.98),
     lambda fx: any("mods: [160]" in f for f in fx), lambda ev: f"key 48 flags {CMD | SHIFT}" in ev)
both("bottom edge = spaces", slide(0.3, 0.01, 0.5, 0.02),
     lambda fx: any("Combo { vk: 39, mods: [162]" in f for f in fx),
     lambda ev: any(e.startswith("key 124 ") and int(e.split()[-1]) & CTRL for e in ev))
both("one press in the bottom-right corner = play", press(0.95, 0.05),
     lambda fx: any("PlayPause" in f for f in fx), lambda ev: len(special(ev, PLAY, False)) == copies)
both("two presses = next track", press(0.95, 0.05, 2),
     lambda fx: any("NextTrack" in f for f in fx) and not any("PlayPause" in f for f in fx),
     lambda ev: len(special(ev, NEXT, False)) == copies and not special(ev, PLAY, False))
both("the middle stays a normal trackpad", slide(0.3, 0.3, 0.7, 0.7) + press(0.5, 0.5),
     lambda fx: not fx, lambda ev: not [e for e in ev if e.startswith(("key", "special", "scroll"))])
both("two fingers never trigger an edge", ["8 90,0.01,0.3 91,0.2,0.3"] + [f"8 90,0.01,{0.3 + i / 100} 91,0.2,{0.3 + i / 100}" for i in range(30)] + ["8"],
     lambda fx: not fx, lambda ev: not special(ev, VOLUME_UP, True))

own = {"sections": {"left": {"slide": "scroll", "momentum": False}, "bottom": {"slide": "zoom"},
                    "right": {"slide": "custom", "forward": "Cmd+Shift+Z", "back": "Cmd+Z"},
                    "topLeft": {"needsClick": False, "clicks": [{"do": "mute"}]}}}
both("scroll follows the finger", slide(0.01, 0.3, 0.02, 0.6), lambda fx: any("Wheel" in f for f in fx),
     lambda ev: sum(int(e.split()[1]) for e in ev if e.startswith("scroll")) > 150, own)
both("zoom = Command and +", slide(0.3, 0.01, 0.6, 0.02), lambda fx: any("CtrlWheel(1)" in f for f in fx),
     lambda ev: f"key 24 flags {CMD}" in ev, own)
both("your own shortcut, with Cmd", slide(0.99, 0.3, 0.98, 0.6), lambda fx: any("vk: 90" in f and "91" in f for f in fx),
     lambda ev: f"key 6 flags {CMD | SHIFT}" in ev, own)
both("a corner that works by tap", slide(0.05, 0.95, 0.05, 0.95, steps=8), lambda fx: any("Mute" in f for f in fx),
     lambda ev: len(special(ev, MUTE, False)) == copies, own)

if live and not ONLY:
    def real_click(m):
        m.wait_for("frame n=1")
        time.sleep(0.15)
        listener.send("down")
        time.sleep(0.1)
        listener.send("up")

    global_id = 500
    log, events = margin([f"8 {global_id},0.95,0.05", f"600 {global_id},0.95,0.05", "8"], during=real_click)
    check("a real click in a corner is hidden from apps", "app mouse down" not in events and "app mouse up" not in events and any("PlayPause" in f for f in effects(log)), summary(log, events))
    log, events = margin([f"8 {global_id},0.5,0.5", f"600 {global_id},0.5,0.5", "8"], during=real_click)
    check("a real click in the middle reaches apps", "app mouse down" in events and "app mouse up" in events, summary(log, events))

    where = {}

    def wander(m):
        listener.send("goto 400 300")
        m.wait_for("effect Tap")
        for _ in range(8):
            listener.send("move 12 7")
            time.sleep(0.02)
        time.sleep(0.1)
        listener.send("where")
        where["during"] = listener.wait_for("pointer")
        m.wait_for("slide end")
        time.sleep(0.1)
        listener.send("move 30 0")
        time.sleep(0.1)
        listener.send("where")
        where["after"] = listener.wait_for("pointer")

    log, events = margin(slide(0.01, 0.3, 0.02, 0.6, hold=700), during=wander)
    check("the pointer stands still during a slide", where.get("during") == "pointer 400 300", where)
    check("and moves again right after it", where.get("after") == "pointer 430 300", where)

troubles = [l for l in all_logs if "[error]" in l]
check("Margin logged no errors", not troubles, troubles)
print("\nall passed" if not fails else f"\n{fails} failed")
if not live:
    print("NOTE: no Accessibility permission here, so only the gestures were checked, not the events.")
sys.exit(bool(fails))
