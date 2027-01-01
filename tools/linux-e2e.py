#!/usr/bin/env python3
"""End-to-end test of the Linux daemon, with no touchpad needed.

A fake multitouch touchpad (created through uinput) drives the real `margin` binary with finger
gestures, and the script reads back the key and wheel events that Margin's virtual keyboard and mouse emit.

    sudo python3 tools/linux-e2e.py target/release/margin [daemon-log-file]

Needs root (for /dev/uinput) and a kernel with uinput. It uses a private config folder in /tmp, so it
never touches your real settings. Note that a desktop session would also see the fake touchpad and move
its pointer, so run it in a VM, a container or WSL, or on a machine you are not using at the time.
"""
import fcntl, json, os, select, struct, subprocess, sys, time

BIN = sys.argv[1]
LOG = sys.argv[2] if len(sys.argv) > 2 else "/tmp/margin_e2e.log"
CFG = "/tmp/margin_e2e_cfg"
W, H = 1000, 500                      # raw touchpad coordinates

EV_SYN, EV_KEY, EV_REL, EV_ABS = 0, 1, 2, 3
REL_HWHEEL, REL_WHEEL, REL_WHEEL_HI_RES, REL_HWHEEL_HI_RES = 0x06, 0x08, 0x0B, 0x0C
BTN_LEFT, BTN_TOUCH, BTN_TOOL_FINGER = 0x110, 0x14A, 0x145
ABS_X, ABS_Y, ABS_MT_SLOT, ABS_MT_POSITION_X, ABS_MT_POSITION_Y, ABS_MT_TRACKING_ID = 0, 1, 0x2F, 0x35, 0x36, 0x39
KEY = {"A": 56, "TAB": 15, "CTRL": 29, "SHIFT": 42, "VOLUP": 115, "VOLDOWN": 114, "PLAYPAUSE": 164, "NEXT": 163, "PREV": 165,
       "BRIGHTUP": 225, "BRIGHTDOWN": 224, "META": 125, "D": 32, "PAGEDOWN": 109, "PAGEUP": 104, "W": 17, "MUTE": 113,
       "LEFT": 105, "RIGHT": 106, "V": 47, "T": 20}
NAME = {v: k for k, v in KEY.items()}

UI_SET_EVBIT, UI_SET_KEYBIT, UI_SET_ABSBIT, UI_SET_PROPBIT = 0x40045564, 0x40045565, 0x40045567, 0x4004556E
UI_DEV_CREATE, UI_DEV_DESTROY = 0x5501, 0x5502


def ev(t, c, v):
    return struct.pack("llHHi", 0, 0, t, c, v)


class FakePad:
    def __init__(self):
        self.fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
        for e in (EV_KEY, EV_ABS, EV_SYN):
            fcntl.ioctl(self.fd, UI_SET_EVBIT, e)
        for k in (BTN_LEFT, BTN_TOUCH, BTN_TOOL_FINGER):
            fcntl.ioctl(self.fd, UI_SET_KEYBIT, k)
        for a in (ABS_X, ABS_Y, ABS_MT_SLOT, ABS_MT_POSITION_X, ABS_MT_POSITION_Y, ABS_MT_TRACKING_ID):
            fcntl.ioctl(self.fd, UI_SET_ABSBIT, a)
        for p in (0, 2):  # INPUT_PROP_POINTER, INPUT_PROP_BUTTONPAD
            fcntl.ioctl(self.fd, UI_SET_PROPBIT, p)
        absmax, absmin = [0] * 64, [0] * 64
        absmax[ABS_X] = absmax[ABS_MT_POSITION_X] = W
        absmax[ABS_Y] = absmax[ABS_MT_POSITION_Y] = H
        absmax[ABS_MT_SLOT] = 4
        absmax[ABS_MT_TRACKING_ID] = 65535
        dev = struct.pack("80sHHHHi", b"Fake Touchpad", 3, 0x1234, 0x5678, 1, 0)
        dev += struct.pack("64i", *absmax) + struct.pack("64i", *absmin) + struct.pack("64i", *([0] * 64)) + struct.pack("64i", *([0] * 64))
        os.write(self.fd, dev)
        fcntl.ioctl(self.fd, UI_DEV_CREATE)
        self.next_id = 100

    def close(self):
        fcntl.ioctl(self.fd, UI_DEV_DESTROY)
        os.close(self.fd)

    def _w(self, *events):
        os.write(self.fd, b"".join(events))

    def down(self, x, y, slot=0):
        self.next_id += 1
        self._w(ev(EV_ABS, ABS_MT_SLOT, slot), ev(EV_ABS, ABS_MT_TRACKING_ID, self.next_id), ev(EV_ABS, ABS_MT_POSITION_X, int(x * W)),
                ev(EV_ABS, ABS_MT_POSITION_Y, int((1 - y) * H)), ev(EV_KEY, BTN_TOUCH, 1), ev(EV_SYN, 0, 0))

    def move(self, x, y, slot=0):
        self._w(ev(EV_ABS, ABS_MT_SLOT, slot), ev(EV_ABS, ABS_MT_POSITION_X, int(x * W)), ev(EV_ABS, ABS_MT_POSITION_Y, int((1 - y) * H)), ev(EV_SYN, 0, 0))

    def up(self, slot=0):
        self._w(ev(EV_ABS, ABS_MT_SLOT, slot), ev(EV_ABS, ABS_MT_TRACKING_ID, -1), ev(EV_KEY, BTN_TOUCH, 0), ev(EV_SYN, 0, 0))

    def click(self, down):
        self._w(ev(EV_KEY, BTN_LEFT, 1 if down else 0), ev(EV_SYN, 0, 0))

    def swipe(self, x0, y0, x1, y1, steps=24, delay=0.012):
        """Finger lands at (x0,y0) in 0..1 pad coordinates (y = 1 is the top) and slides to (x1,y1)."""
        self.down(x0, y0)
        for i in range(1, steps + 1):
            time.sleep(delay)
            self.move(x0 + (x1 - x0) * i / steps, y0 + (y1 - y0) * i / steps)
        time.sleep(0.03)
        self.up()


def event_node(name):
    block = ""
    for line in open("/proc/bus/input/devices"):
        if line.strip() == "":
            block = ""
            continue
        block += line
        if "Handlers=" in line and f'Name="{name}"' in block:
            # "H: Handlers=event2 mouse1": the first handler is glued to "Handlers="
            for tok in line.split("Handlers=", 1)[1].split():
                if tok.startswith("event"):
                    return "/dev/input/" + tok
    return None


def wait_for(fn, timeout, what):
    end = time.time() + timeout
    while time.time() < end:
        r = fn()
        if r:
            return r
        time.sleep(0.1)
    raise SystemExit(f"timed out waiting for {what}")


def drain(fd, settle=0.6):
    """Collect key events from the daemon's keyboard until it has been quiet for `settle` seconds."""
    out, last = [], time.time()
    while time.time() - last < settle:
        r, _, _ = select.select([fd], [], [], 0.05)
        if not r:
            continue
        data = os.read(fd, 24 * 64)
        for i in range(0, len(data), 24):
            _, _, t, c, v = struct.unpack("llHHi", data[i:i + 24])
            if t == EV_KEY:
                out.append((NAME.get(c, str(c)), v))
                last = time.time()
    return out


def drain_wheel(fd, settle=0.6):
    """Collect wheel events from the daemon's mouse until it has been quiet for `settle` seconds."""
    out, last = {}, time.time()
    while time.time() - last < settle:
        r, _, _ = select.select([fd], [], [], 0.05)
        if not r:
            continue
        data = os.read(fd, 24 * 64)
        for i in range(0, len(data), 24):
            _, _, t, c, v = struct.unpack("llHHi", data[i:i + 24])
            if t == EV_REL:
                out.setdefault(c, []).append(v)
                last = time.time()
    return out


def write_settings(mutate):
    path = f"{CFG}/margin/settings.json"
    s = json.load(open(path))
    mutate(s)
    json.dump(s, open(path, "w"), indent=2)
    time.sleep(1.6)  # the daemon checks the file once a second


results = []


def check(name, ok, detail=""):
    results.append(ok)
    print(("PASS  " if ok else "FAIL  ") + name + (f"   got: {detail!r}" if not ok else ""))


def presses(events, key):
    return sum(1 for k, v in events if k == key and v == 1)


def main():
    subprocess.run(["rm", "-rf", CFG])
    os.makedirs(CFG)
    pad = FakePad()
    env = dict(os.environ, XDG_CONFIG_HOME=CFG, XDG_RUNTIME_DIR=CFG)
    daemon = subprocess.Popen([BIN, "--diag"], env=env, stdout=open(LOG, "w"), stderr=subprocess.STDOUT)
    try:
        kb = wait_for(lambda: event_node("Margin virtual keyboard"), 8, "the daemon's virtual keyboard")
        wait_for(lambda: "touchpad: Fake Touchpad" in open(LOG).read(), 8, "the daemon to find the fake touchpad")
        fd = os.open(kb, os.O_RDONLY | os.O_NONBLOCK)
        mouse = os.open(wait_for(lambda: event_node("Margin virtual mouse"), 8, "the daemon's virtual mouse"), os.O_RDONLY | os.O_NONBLOCK)
        time.sleep(0.5)

        # 1. left edge, slide up: volume up (default: left = volume)
        pad.swipe(0.01, 0.30, 0.01, 0.62)
        e = drain(fd)
        check("left edge slide up -> volume up", presses(e, "VOLUP") >= 2 and presses(e, "VOLDOWN") == 0, e)

        # 2. left edge, slide down: volume down
        pad.swipe(0.01, 0.70, 0.01, 0.38)
        e = drain(fd)
        check("left edge slide down -> volume down", presses(e, "VOLDOWN") >= 2 and presses(e, "VOLUP") == 0, e)

        # 3. top edge, slide right: Alt held, Tab pressed, Alt released after the finger lifts (default: top = Alt+Tab)
        pad.down(0.30, 0.995)
        for i in range(1, 25):
            time.sleep(0.012)
            pad.move(0.30 + 0.30 * i / 24, 0.995)
        time.sleep(0.4)
        mid = drain(fd, 0.3)
        pad.up()
        late = drain(fd)
        allev = mid + late
        check("top edge slide right -> Alt held + Tab", allev[:1] == [("A", 1)] and presses(allev, "TAB") >= 1, allev)
        check("Alt is released only when the finger lifts", ("A", 1) in mid and ("A", 0) not in mid and allev[-1:] == [("A", 0)], f"mid={mid} late={late}")

        # 4. a finger that lands inside the pad and drifts onto the edge is ordinary pointer use
        pad.swipe(0.30, 0.50, 0.01, 0.50, steps=10)
        pad.swipe(0.01, 0.55, 0.01, 0.90, steps=12) if False else None
        e = drain(fd)
        check("finger starting inside the pad triggers nothing", e == [], e)

        # 5. two fingers never trigger
        pad.down(0.01, 0.30, slot=0)
        pad.down(0.60, 0.30, slot=1)
        for i in range(1, 15):
            time.sleep(0.012)
            pad.move(0.01, 0.30 + 0.02 * i, slot=0)
        pad.up(0)
        pad.up(1)
        e = drain(fd)
        check("two-finger contact triggers nothing", e == [], e)

        # 6. corner press: bottom-right, one press -> play/pause after the multi-click wait (default: 3 actions there)
        pad.down(0.97, 0.03)
        time.sleep(0.05)
        pad.click(True)
        time.sleep(0.05)
        pad.click(False)
        time.sleep(0.05)
        pad.up()
        e = drain(fd, 1.0)
        check("bottom-right corner, 1 press -> play/pause", e == [("PLAYPAUSE", 1), ("PLAYPAUSE", 0)], e)

        # 7. corner, 2 quick presses -> next track
        pad.down(0.97, 0.03)
        for _ in range(2):
            time.sleep(0.06)
            pad.click(True)
            time.sleep(0.05)
            pad.click(False)
        time.sleep(0.05)
        pad.up()
        e = drain(fd, 1.0)
        check("bottom-right corner, 2 presses -> next track", e == [("NEXT", 1), ("NEXT", 0)], e)

        # 8. top-left corner, 1 press -> show desktop (Super+D)
        pad.down(0.03, 0.97)
        time.sleep(0.05)
        pad.click(True)
        time.sleep(0.05)
        pad.click(False)
        time.sleep(0.05)
        pad.up()
        e = drain(fd, 0.8)
        check("top-left corner -> Super+D", e == [("META", 1), ("D", 1), ("D", 0), ("META", 0)], e)

        # 9. settings change is picked up without a restart: left edge = brightness
        write_settings(lambda s: s["sections"]["left"].update(slide="brightness"))
        pad.swipe(0.01, 0.30, 0.01, 0.62)
        e = drain(fd)
        check("settings reload: left edge now brightness", presses(e, "BRIGHTUP") >= 1 and presses(e, "VOLUP") == 0, e)

        # 9b. split left edge: brightness on the top half, volume on the bottom half
        write_settings(lambda s: s["sections"]["left"].update(secondHalf={"slide": "volume"}))
        pad.swipe(0.01, 0.20, 0.01, 0.45)
        e = drain(fd)
        check("split edge, bottom half -> its own action (volume)", presses(e, "VOLUP") >= 1 and presses(e, "BRIGHTUP") == 0, e)
        pad.swipe(0.01, 0.55, 0.01, 0.80)
        e = drain(fd)
        check("split edge, top half -> the edge's action (brightness)", presses(e, "BRIGHTUP") >= 1 and presses(e, "VOLUP") == 0, e)
        write_settings(lambda s: s["sections"]["left"].pop("secondHalf"))

        # 10. custom keys on the right edge: Ctrl+PageDown / Ctrl+PageUp, no hold
        def custom(s):
            s["sections"]["right"].update(slide="custom", forward="Ctrl+PageDown", back="Ctrl+PageUp", holdModifiers=False)
        write_settings(custom)
        pad.swipe(0.99, 0.30, 0.99, 0.75)
        e = drain(fd)
        ok = presses(e, "PAGEDOWN") >= 1 and presses(e, "CTRL") == presses(e, "PAGEDOWN") and all(v in (0, 1) for _, v in e)
        check("custom keys: Ctrl+PageDown per step", ok, e)

        # 11. press and hold a corner: bottom-left 1 press = next track, held = mute
        def hold(s):
            s["sections"]["bottomLeft"] = {"clicks": [{"do": "nextTrack"}], "longPress": {"do": "mute"}}
        write_settings(hold)
        pad.down(0.03, 0.03)
        time.sleep(0.05)
        pad.click(True)
        time.sleep(0.8)            # longer than the half-second hold
        mid = drain(fd, 0.2)
        pad.click(False)
        time.sleep(0.05)
        pad.up()
        late = drain(fd, 0.8)
        check("held corner -> its long-press action, while still held", mid == [("MUTE", 1), ("MUTE", 0)], mid)
        check("releasing a held corner runs no click action", late == [], late)
        pad.down(0.03, 0.03)
        time.sleep(0.05)
        pad.click(True)
        time.sleep(0.1)
        pad.click(False)
        time.sleep(0.05)
        pad.up()
        e = drain(fd, 0.8)
        check("short press on that corner -> its 1-press action", e == [("NEXT", 1), ("NEXT", 0)], e)

        # 12. a click waiting for more clicks isn't lost when another corner is pressed right after
        pad.down(0.97, 0.03)       # bottom-right: 1 press = play/pause, but it waits for a 2nd or 3rd
        time.sleep(0.05)
        pad.click(True)
        time.sleep(0.05)
        pad.click(False)
        time.sleep(0.03)
        pad.up()
        time.sleep(0.05)
        pad.down(0.03, 0.97)       # top-left within the wait: show desktop
        time.sleep(0.05)
        pad.click(True)
        time.sleep(0.05)
        pad.click(False)
        time.sleep(0.05)
        pad.up()
        e = drain(fd, 1.0)
        check("waiting corner click runs before the next corner's",
              e == [("PLAYPAUSE", 1), ("PLAYPAUSE", 0), ("META", 1), ("D", 1), ("D", 0), ("META", 0)], e)

        # 13. a broken settings.json is kept as a copy and the running settings stay (left = brightness)
        path = f"{CFG}/margin/settings.json"
        good = open(path).read()
        open(path, "w").write('{ "enabled": true, "speed": "fast" "oops" }')
        time.sleep(1.6)
        pad.swipe(0.01, 0.30, 0.01, 0.62)
        e = drain(fd)
        check("broken settings.json: keeps the settings it had", presses(e, "BRIGHTUP") >= 1 and presses(e, "VOLUP") == 0, e)
        check("broken settings.json: a copy is kept as settings.json.broken",
              os.path.exists(path + ".broken") and "oops" in open(path + ".broken").read())
        open(path, "w").write(good)
        time.sleep(1.6)

        # 14. scroll: the right edge scrolls up and down in small pieces that follow the finger, the bottom edge sideways
        def scroll(s):
            s["sections"]["right"] = {"slide": "scroll"}
            s["sections"]["bottom"] = {"slide": "scroll"}
        write_settings(scroll)
        drain_wheel(mouse, 0.2)
        pad.swipe(0.99, 0.30, 0.99, 0.75)
        w = drain_wheel(mouse)
        hi, lo = w.get(REL_WHEEL_HI_RES, []), w.get(REL_WHEEL, [])
        check("scroll edge, slide up -> smooth wheel up",
              len(hi) >= 12 and all(v > 0 for v in hi) and sorted(hi)[len(hi) // 2] < 120
              and sum(lo) == sum(hi) // 120 and REL_HWHEEL_HI_RES not in w, w)
        flicked = sum(hi)
        pad.swipe(0.99, 0.75, 0.99, 0.30)
        w = drain_wheel(mouse)
        check("scroll edge, slide down -> wheel down", w.get(REL_WHEEL_HI_RES) and all(v < 0 for v in w[REL_WHEEL_HI_RES]), w)
        pad.swipe(0.30, 0.005, 0.70, 0.005)
        w = drain_wheel(mouse)
        check("scroll on the bottom edge, slide right -> sideways wheel right",
              w.get(REL_HWHEEL_HI_RES) and all(v > 0 for v in w[REL_HWHEEL_HI_RES]) and REL_WHEEL_HI_RES not in w, w)
        e = drain(fd, 0.1)
        check("scroll sends no keys", e == [], e)

        # a quick slide keeps scrolling after the finger lifts (momentum); without it, it stops at once
        write_settings(lambda s: s["sections"]["right"].update(momentum=False))
        drain_wheel(mouse, 0.2)
        pad.swipe(0.99, 0.30, 0.99, 0.75)
        plain = sum(drain_wheel(mouse).get(REL_WHEEL_HI_RES, []))
        check("momentum: a flick scrolls further than the same slide without it", flicked > plain * 1.3 and plain > 0,
              f"with {flicked}, without {plain}")
        write_settings(lambda s: s["sections"]["right"].update(reverse=True))
        drain_wheel(mouse, 0.2)
        pad.swipe(0.99, 0.30, 0.99, 0.75)
        w = drain_wheel(mouse)
        check("reverse: sliding up scrolls down", w.get(REL_WHEEL_HI_RES) and all(v < 0 for v in w[REL_WHEEL_HI_RES]), w)

        # 15. corners that work by touch: a tap runs the 1-tap action, a still touch the hold action
        def touch(s):
            s["sections"]["topLeft"] = {"clicks": [{"do": "showDesktop"}, {"do": "playPause"}], "needsClick": False}
            s["sections"]["bottomLeft"] = {"clicks": [{"do": "nextTrack"}], "longPress": {"do": "mute"}, "needsClick": False}
        write_settings(touch)
        pad.down(0.03, 0.97)
        time.sleep(0.06)
        pad.up()
        e = drain(fd, 0.8)
        check("tap on a touch corner -> its action (Super+D)", e == [("META", 1), ("D", 1), ("D", 0), ("META", 0)], e)
        for _ in range(2):
            pad.down(0.03, 0.97)
            time.sleep(0.12)
            pad.up()
            time.sleep(0.15)
        e = drain(fd, 0.8)
        check("two slow taps on a touch corner -> its 2-tap action", e == [("PLAYPAUSE", 1), ("PLAYPAUSE", 0)], e)
        pad.down(0.03, 0.03)
        time.sleep(0.8)
        mid = drain(fd, 0.2)
        pad.up()
        late = drain(fd, 0.8)
        check("touch and hold a touch corner -> its hold action, and no tap after", mid == [("MUTE", 1), ("MUTE", 0)] and late == [], f"mid={mid} late={late}")

        # 16. several fingers anywhere on the pad: a swipe presses its keys once, a tap runs its action
        def gestures(s):
            s["sections"]["fourFingerLeftRight"] = {"slide": "custom", "forward": "Ctrl+PageDown", "back": "Ctrl+PageUp"}
            s["sections"]["fourFingerUpDown"] = {"slide": "volume"}
            s["sections"]["fourFingerTap"] = {"clicks": [{"do": "keys", "value": "Ctrl+W"}]}
        write_settings(gestures)

        def hand(n, dx, dy, steps=20):
            at = lambda i, k: (0.3 + 0.1 * i + dx * k / steps, 0.5 + dy * k / steps)
            for i in range(n):
                pad.down(*at(i, 0), slot=i)
                time.sleep(0.008)
            for k in range(1, steps + 1):
                time.sleep(0.01)
                for i in range(n):
                    if dx or dy:
                        pad.move(*at(i, k), slot=i)
            for i in range(n):
                pad.up(i)

        hand(4, 0.35, 0.0)
        e = drain(fd)
        check("four-finger swipe right -> its shortcut, once", presses(e, "PAGEDOWN") == 1 and presses(e, "PAGEUP") == 0 and len(e) == 4, e)
        hand(4, 0.0, 0.3)
        e = drain(fd)
        check("four-finger swipe up -> volume follows the fingers", presses(e, "VOLUP") >= 3 and presses(e, "VOLDOWN") == 0, e)
        hand(4, 0.0, 0.0, steps=8)
        e = drain(fd)
        check("four-finger tap -> its shortcut", e == [("CTRL", 1), ("W", 1), ("W", 0), ("CTRL", 0)], e)
        hand(3, 0.35, 0.0)
        hand(3, 0.0, 0.0, steps=8)
        hand(2, 0.0, 0.3)
        e = drain(fd)
        check("gestures without an action, and two fingers: nothing", e == [], e)

        # 16b. a different action each way, and a list of actions with a wait
        def lists(s):
            s["sections"]["threeFingerLeftRight"] = {"slide": "actions", "clicks": [{"do": "windowRight"}, {"do": "windowLeft"}]}
            s["sections"]["fiveFingerTap"] = {"clicks": [{"do": "several", "steps": [
                {"do": "mute"}, {"do": "wait", "value": "600"}, {"do": "keys", "value": "Ctrl+V"}, {"do": "nextTrack"}]}]}
        write_settings(lists)
        hand(3, 0.35, 0.0)
        e = drain(fd)
        check("three-finger swipe right -> window to the right half", e == [("META", 1), ("RIGHT", 1), ("RIGHT", 0), ("META", 0)], e)
        hand(3, -0.25, 0.0)
        e = drain(fd)
        check("three-finger swipe left -> window to the left half", e == [("META", 1), ("LEFT", 1), ("LEFT", 0), ("META", 0)], e)
        hand(5, 0.0, 0.0, steps=8)
        first = drain(fd, 0.3)
        check("list of actions: runs up to its wait", first == [("MUTE", 1), ("MUTE", 0)], first)
        rest = drain(fd, 1.0)
        check("list of actions: goes on after its wait",
              rest == [("CTRL", 1), ("V", 1), ("V", 0), ("CTRL", 0), ("NEXT", 1), ("NEXT", 0)], rest)
        write_settings(lambda s: [s["sections"].pop(k) for k in ("threeFingerLeftRight", "fiveFingerTap")])

        # 16c. holding with several fingers, a second tap, pinches, and two fingers
        def more(s):
            s["holdMs"] = 800
            s["sections"]["threeFingerTap"] = {"clicks": [{"do": "newTab"}, {"do": "closeTab"}], "longPress": {"do": "mute"}}
            s["sections"]["fiveFingerPinch"] = {"slide": "actions", "clicks": [{"do": "playPause"}, {"do": "nextTrack"}]}
            s["sections"]["twoFingerLeftRight"] = {"slide": "seek"}
        write_settings(more)
        hand(3, 0.0, 0.0, steps=60)
        e = drain(fd, 0.8)
        check("three fingers resting 0.6 s: not long enough for 0.8 s", e == [], e)
        hand(3, 0.0, 0.0, steps=100)
        e = drain(fd, 0.8)
        check("three fingers resting 1 s -> the hold action", e == [("MUTE", 1), ("MUTE", 0)], e)
        hand(3, 0.0, 0.0, steps=8)
        e = drain(fd, 0.8)
        check("three-finger tap -> a new browser tab", e == [("CTRL", 1), ("T", 1), ("T", 0), ("CTRL", 0)], e)
        hand(3, 0.0, 0.0, steps=8)
        time.sleep(0.08)
        hand(3, 0.0, 0.0, steps=8)
        e = drain(fd, 0.8)
        check("three-finger double tap -> closes the tab", e == [("CTRL", 1), ("W", 1), ("W", 0), ("CTRL", 0)], e)

        def pinch(r0, r1, steps=20):
            turn = [(0.0, -1.0), (-0.95, -0.3), (-0.6, 0.8), (0.6, 0.8), (0.95, -0.3)]
            at = lambda i, k: (0.5 + turn[i][0] * (r0 + (r1 - r0) * k / steps) / 1.6, 0.5 + turn[i][1] * (r0 + (r1 - r0) * k / steps))
            for i in range(5):
                pad.down(*at(i, 0), slot=i)
                time.sleep(0.008)
            for k in range(steps + 1):
                time.sleep(0.012)
                for i in range(5):
                    pad.move(*at(i, k), slot=i)
            for i in range(5):
                pad.up(i)
        pinch(0.15, 0.4)
        e = drain(fd)
        check("five fingers apart -> play / pause, once", e == [("PLAYPAUSE", 1), ("PLAYPAUSE", 0)], e)
        pinch(0.4, 0.15)
        e = drain(fd)
        check("five fingers together -> next track, once", e == [("NEXT", 1), ("NEXT", 0)], e)
        hand(2, 0.35, 0.0)
        e = drain(fd)
        check("two-finger swipe right -> seeks forward", presses(e, "RIGHT") >= 3 and presses(e, "LEFT") == 0, e)
        def own_step(s):
            s["sections"]["twoFingerLeftRight"]["stepPercent"] = 15
            s["sections"]["threeFingerLeftRight"] = {"slide": "actions", "repeat": True, "stepPercent": 8, "clicks": [{"do": "nextTab"}]}
        write_settings(own_step)
        hand(2, 0.35, 0.0)
        e = drain(fd)
        check("15% per step -> the same swipe seeks less", 1 <= presses(e, "RIGHT") <= 2, e)
        hand(3, 0.35, 0.0)
        e = drain(fd)
        check("a repeating action runs again and again", 3 <= presses(e, "TAB") <= 4, e)
        hand(2, 0.0, 0.3)
        e = drain(fd)
        check("two fingers up and down stay with the desktop", e == [], e)
        write_settings(lambda s: [s.pop("holdMs")] + [s["sections"].pop(k) for k in ("threeFingerTap", "fiveFingerPinch", "twoFingerLeftRight", "threeFingerLeftRight")])

        # 17. a disabled Margin does nothing
        write_settings(lambda s: s.update(enabled=False))
        pad.swipe(0.01, 0.30, 0.01, 0.62)
        hand(4, 0.35, 0.0)
        e = drain(fd)
        check("Margin off: no output", e == [], e)
    finally:
        daemon.terminate()
        try:
            daemon.wait(5)
        except Exception:
            daemon.kill()
        pad.close()
        print("--- daemon log ---")
        print("(full log: " + LOG + ")")

    passed = sum(results)
    print(f"\n{passed}/{len(results)} checks passed")
    sys.exit(0 if passed == len(results) else 1)


main()
