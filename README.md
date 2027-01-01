<p align="center">
  <img src="docs/images/logo.png" alt="Margin logo" width="128" height="128">
</p>

<h1 align="center">Margin</h1>

<p align="center">
  <strong>Turn the edges and corners of your touchpad into controls.</strong><br>
  Slide along an edge for volume, brightness, seeking or Alt+Tab. Press a corner to run anything. You choose what each one does.
</p>

<p align="center">
  <img alt="Platforms: Windows 10 and 11, Linux" src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux-0078d4">
  <img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-dea584">
  <img alt="Size: about 0.7 MB" src="https://img.shields.io/badge/binary-~0.7%20MB-2ea44f">
  <img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue">
</p>

<p align="center">
  <img src="docs/images/settings.png" alt="The Margin settings window: the on/off switch, a map of the touchpad with every edge and corner assigned and the left edge split into volume and brightness halves, a table of two- to five-finger gestures under it, and the editor for the bottom half of the left edge" width="760">
</p>

Most laptop touchpads only use their middle for gestures. Margin uses the unused strip around the outside:

- **Slide a finger along an edge** to change volume or screen brightness, scrub a video, scroll like the old touchpad scroll strips, zoom, flip through windows or tabs, skip tracks, or switch virtual desktops. No function keys needed. **Split an edge in two** to put two of these on it.
- **Press or tap a corner** once, twice or three times, or hold it, to run a different action each time: mute, screenshot, lock the PC, open an app or website, press any shortcut, or run a command.
- **Swipe, tap, hold or pinch with two to five fingers** anywhere on the touchpad: switch browser tabs, change the volume, close a tab, or anything else an edge or corner can do.
- **Record your own shortcuts** for each slide direction, so an edge can drive any app.
- **Change things per app** (Windows): the bottom edge can seek in your video player and switch tabs in your browser. Margin can also **turn itself off while a full-screen game or video is in front**, or work **only while you hold a key**.

Everything in the middle of the touchpad stays a normal touchpad. Margin is one small native program (about 0.7 MB) that needs nothing installed, uses no network and sends no telemetry.

## Install

**Windows 10 / 11.** Open PowerShell and run:

```powershell
irm https://raw.githubusercontent.com/arxhr007/margin/main/scripts/install.ps1 | iex
```

**Linux** (64-bit Intel/AMD, any distribution with systemd). Run in a terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/arxhr007/margin/main/scripts/install.sh | sh
```

Both scripts download the latest release, check its SHA-256, install it for your user only, and start it. They are short, so you can [read the Windows one](scripts/install.ps1) and [the Linux one](scripts/install.sh) first.

<details>
<summary><b>Installer options, manual download, build from source</b></summary>

**Windows options** (set before the command):

```powershell
$env:MARGIN_AUTOSTART = 1          # also start Margin when you sign in
$env:MARGIN_VERSION = "v0.4.0"     # a specific release instead of the latest
$env:MARGIN_UNINSTALL = 1          # remove Margin (your settings are kept)
```

It installs to `%LOCALAPPDATA%\Programs\Margin`, adds a Start Menu shortcut and needs no administrator rights. A file fetched this way is not marked as "downloaded from the internet", so SmartScreen does not warn about it.

**Linux options** (after `sh -s --`):

```sh
curl -fsSL https://raw.githubusercontent.com/arxhr007/margin/main/scripts/install.sh | sh -s -- --version v0.4.0
#   --no-service       don't set up the systemd user service
#   --no-permissions   don't touch udev rules or groups
#   --uninstall        remove Margin (your settings are kept)
```

It installs `~/.local/bin/margin`, does one `sudo` step for the permissions described under [Linux](#linux), and sets up a systemd user service that starts with your desktop session.

**Manual download.** Every [release](../../releases) has `margin.exe` (Windows), `margin-linux-x86_64` and `margin-linux-aarch64` (Linux, static, no dependencies), each with a `.sha256` file. On other CPUs, build from source.

**Build from source** (needs the [Rust toolchain](https://rustup.rs); on Windows also the "Desktop development with C++" build tools):

```sh
git clone https://github.com/arxhr007/margin.git
cd margin
cargo build --release     # target/release/margin  (margin.exe on Windows)
```

> The Windows exe is not code-signed. If you download it in a browser, SmartScreen may say "Windows protected your PC": choose **More info → Run anyway**. The PowerShell installer avoids this.
</details>

## Contents

[Screenshots](#screenshots) · [Using Margin](#using-margin) · [Custom keys](#custom-keys) · [Per-app settings](#per-app-settings) · [Export and import](#export-and-import) · [Linux](#linux) · [Settings file](#settings-file) · [Troubleshooting](#troubleshooting) · [How it works](#how-it-works) · [Build and test](#build-and-test) · [Related projects](#related-projects) · [Code signing policy](#code-signing-policy) · [Contributing](#contributing) · [License](#license)

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/images/custom-keys.png" alt="Custom keys editor with Alt+Tab recorded for the top edge"><br><sub><b>Custom keys.</b> Record a shortcut for each slide direction, or pick a preset.</sub></td>
    <td width="50%"><img src="docs/images/corner-actions.png" alt="Corner editor with different actions for one, two and three presses and for press and hold"><br><sub><b>Corners.</b> One, two or three presses, or a press and hold, each run a different action.</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/actions.png" alt="The editor for a five-finger tap that opens Notepad, waits 800 ms, presses Ctrl+V and puts the window on the left half of the screen"><br><sub><b>Several actions.</b> One press, tap or swipe can do up to 20 things in a row.</sub></td>
    <td width="50%"><img src="docs/images/hold-key.png" alt="The settings window with Right Ctrl chosen at Works while holding"><br><sub><b>Only while holding a key.</b> Gestures wait until you hold it, so none starts by accident.</sub></td>
  </tr>
</table>

<p align="center">
  <img src="docs/images/gestures.png" alt="The editor for a four-finger swipe left or right, set to Ctrl+Tab and Ctrl+Shift+Tab, with the table of gestures filled in under the touchpad map" width="760">
  <br><sub><b>Gestures.</b> Swipe, tap, hold or pinch with two to five fingers, here to seek in a video, switch browser tabs, change the volume and zoom.</sub>
</p>

<p align="center">
  <img src="docs/images/hud-brightness.png" alt="On-screen display showing Brightness 70%" height="61">
  &nbsp;&nbsp;&nbsp;
  <img src="docs/images/hud-seek.png" alt="On-screen display showing a seek of 10 seconds" height="61">
  <br><sub>The small on-screen display for brightness and seeking on Windows. Volume uses the normal Windows volume flyout. Untick <b>Show brightness and seek pop-up</b> at the bottom of the settings window to hide it.</sub>
</p>

<p align="center">
  <img src="docs/images/linux-settings.png" alt="The Linux settings page in a browser: touchpad map, table of gestures and the editor for a four-finger swipe" width="760">
  <br><sub>On Linux the settings open as a page in your browser (<code>margin settings</code>), with the same map and editors.</sub>
</p>

## Using Margin

On Windows, left-click the tray icon (or launch `margin.exe` again) to open settings. On Linux, run `margin settings`.

### Edges: slide along them

Click an edge on the touchpad map, then choose what sliding along it controls:

| Action | Slide one way | Slide the other way |
| --- | --- | --- |
| **Volume** | louder | quieter |
| **Screen brightness** | brighter | dimmer |
| **Seek video / audio** | forward (shows `+10s`) | back |
| **Zoom** | zoom in | zoom out (Ctrl + mouse wheel) |
| **Switch tabs / windows (Alt+Tab)** | next window | previous window (the Alt+Tab picker stays open until you lift your finger) |
| **Previous / next track** | next | previous |
| **Switch virtual desktops** | desktop to the right | desktop to the left |
| **Custom keys** | your shortcut | your other shortcut |
| **Scroll** | scroll up (on the top or bottom edge: right) | scroll down (left). Smooth, like dragging a scroll bar; the window under the pointer scrolls |
| **A different action each way** | any [action](#actions), once per slide | any other action, once per slide |

For **Scroll**, two more boxes: **Reverse direction (natural scrolling)** makes the page follow your finger instead, and **Keep scrolling after a quick flick** (on by default) lets a fast slide carry on and slow down after you lift your finger, like on a phone. Touching the pad stops it.

**Split an edge in two:** tick **Split in two halves, each with its own action** in the edge's editor, then click a half on the map (or pick it in the list under the box) and choose its action. For example volume on the top half of the left edge and brightness on the bottom half. A slide keeps the action of the half it started in, even when it moves on into the other half. *Needs a click* counts for the whole edge.

Slide **up or right** for "more / next" and **down or left** for "less / previous". The *Speed* setting changes how far you must slide per step. To tune one edge, swipe or pinch by itself, choose its **Distance per step** in its editor, from 1% to 30% of the touchpad: a short distance does more in one swipe, a long one less. *Automatic* follows *Speed*. On Windows, hold **Ctrl + Shift** while sliding for fine steps (not for *Scroll*, where those keys would change what the wheel does).

### Touch or click

Each edge and corner either works by touch or needs the touchpad to click. Tick or untick **Needs a click** in its editor. The **Every edge and corner needs a click** box at the top of the window changes them all at once; it shows a dash when they differ. On Linux, edges always work by touch and the box at the top is for the corners.

- **Edges by touch** (default): bring a finger in from the laptop body onto the edge, then move along it. No click. A finger that first lands inside the touchpad, or any two-finger contact, never triggers it.
- **Edges that need a click** (Windows): rest a finger on the edge, press until the touchpad clicks, and slide without letting go. The hardest to trigger by accident.
- **Corners that need a click** (default): press until the touchpad physically clicks. Taps are ignored.
- **Corners by touch**: a quick tap that doesn't move away counts as a click, and resting the finger still counts as press and hold. Use this when your touchpad doesn't click everywhere: many only click near the bottom, so the top corners can't be pressed. On Windows the tap's own click is hidden from apps.

On Windows, while a slide runs the pointer stays still and nothing is clicked underneath.

### Corners: press or tap them

Each corner can run a different action for **1, 2 or 3 presses** (or taps), and one more for **press and hold** (or touch and hold): keep it pressed or touched for half a second. Next to it you can choose a longer time, up to 2 seconds; it counts for every corner and finger tap.

Defaults: top-left = show desktop, top-right = Task View (1 press) / notifications (2), bottom-left = lock, bottom-right = play/pause (1) / next (2) / previous (3). On the edges: left = volume, right = brightness, top = switch windows, bottom = switch virtual desktops.

The **Edge size** and **Corner size** sliders change how big each zone is. The map always shows the real zones. On Windows, orange dots on the map show where your fingers are on the pad.

### Actions

Corners, finger taps, and edges or swipes set to *A different action each way* can run any of these:

- **Media and system:** Mute · Play / pause · Next / previous track · Screenshot · Task View / overview · Show desktop · Lock the PC · Notifications
- **The window in front:** left half of the screen · right half · maximize / restore · minimize · move to the next screen · close
- **Browser:** new tab · close the tab · reopen the closed tab · next / previous tab · back / forward · reload. They press the usual shortcut, so they work in every common browser, and go to whichever app is in front
- **Your own:** **Open an app** · **Open a website** · **Press a shortcut** · **Run a command**
- **Several actions**, one after another

For **Several actions**, click **Edit actions**, then add up to 20 and put them in order. Put a **Wait** after opening an app, so it is ready for what comes next: *Open an app* `notepad`, *Wait* `800` milliseconds, *Press a shortcut* `Ctrl+V`. While a list is waiting, starting another one does nothing.

Windows doesn't let Margin move or close windows of apps that run as administrator. On Linux, window actions press the default shortcuts of GNOME or KDE; if you changed those, use *Press a shortcut* instead.

### Two to five fingers: swipe, tap, hold or pinch

Under the touchpad map is a table of gestures that work anywhere on the pad, not only at its edges. For each number of fingers you can choose an action for **swiping left / right**, one for **swiping up / down**, one for a **pinch** out and in, and up to four for **one, two or three taps** and for **resting the fingers** without moving. Swipes and pinches have the same actions as edges, taps the same as corners. For example, with four fingers:

| Gesture | Set it to |
| --- | --- |
| swipe left / right | *Custom keys*, preset *Ctrl+Tab: switch browser tabs* |
| swipe up / down | *Volume* |
| tap | *Browser: close the tab* |
| pinch | *Zoom in / out* |

To arrange windows, set the three-finger swipe left / right to *A different action each way*, with the right half of the screen for one direction and the left half for the other.

Volume, brightness, seeking, zooming, scrolling and Alt+Tab follow your fingers for as long as you swipe or pinch. Tracks, desktops and custom keys are pressed **once per swipe**; tick **Repeat for as long as the fingers move** for more. *A different action each way* runs once too, unless you tick the same box. All gestures start out as *Nothing*. When two or three taps have an action, a single tap waits a moment to see whether another follows.

**Two fingers** can swipe left / right, for example to seek in a video, and tap or hold. Scrolling up and down and pinching to zoom stay with your system.

- A two-finger swipe can also scroll apps that scroll sideways. On Windows Margin hides that scrolling where Windows lets it, but some apps read the touchpad themselves. On Linux it can't be hidden.
- On Windows, a two-finger tap with an action replaces the right click; hold **Ctrl, Alt or Shift** while tapping to right-click anyway, or leave *1 tap* at *Nothing*. On Linux you get both.
- To limit this to your video player, set it there only: see [Per-app settings](#per-app-settings).

**Turn off the gestures your system already has**, or both will react; Margin can't block them. On Windows 11, open *Settings > Bluetooth & devices > Touchpad* (the **Windows touchpad settings** button takes you there) and set swipes and taps to *Nothing* under *Three-finger gestures* and *Four-finger gestures*, for the ones you want to use in Margin. On Linux, GNOME, KDE and other desktops have their own three- and four-finger swipes; where they can't be turned off, use the number of fingers they leave free.

Five fingers need a touchpad that can tell five apart. On Windows you can check: rest five fingers on it with the settings window open, and count the orange dots on the map.

### Full-screen apps and games

On Windows, tick **Turn off while a full-screen app or game is in front** at the top of the settings window, and Margin steps aside whenever the window in front fills the whole screen: a game, a video in full screen, a slideshow. It comes back on by itself when you leave full screen. An ordinary maximized window doesn't count. Off by default, because many people like to change the volume or seek during a full-screen video. On Linux this setting isn't used yet.

### Only while holding a key

If you set gestures off by accident, let them work only while you hold a key (Windows). Choose the key at **Works while holding** at the top right of the settings window.

- **Key up:** a completely normal touchpad. Edges, corners and finger gestures do nothing, and clicks in the corners reach your apps.
- **Key held:** everything you set up in Margin works.
- **Key released:** a slide or swipe stops at once. A tap or press you began while holding the key still counts.

| Key | What else it does |
| --- | --- |
| *Ctrl*, *Alt*, *Shift* or *Windows*, left or right | Works as usual, also in shortcuts like `Ctrl+C`. When a gesture starts, Margin lets go of the key for your apps, so it can't mix with the shortcuts Margin presses. Let go of it and press it again to use it in a shortcut. |
| *Caps Lock*, *Menu*, *Insert*, *Scroll Lock*, *F13* to *F24* | Nothing while Margin is on. When Margin is off, or steps aside for a full-screen app, it works as usual. |

- Windows has shortcuts of its own on *Shift*: pressing it five times asks about Sticky Keys, and holding the right one for eight seconds about Filter Keys. If they get in your way, turn them off in *Settings > Accessibility > Keyboard*.
- The *Fn* key can't be used: most laptops handle it themselves and don't tell Windows about it.
- While an app that runs **as administrator** is in front, Windows doesn't tell Margin about the key, so gestures don't work there.

To notice the key, Margin has to install a keyboard hook, which Windows calls for every key you press. Margin only checks whether it is the key you chose, and doesn't keep, log or send any others. Without this setting the hook isn't installed. The code is in [`src/hook.rs`](src/hook.rs).

## Custom keys

Choose **Custom keys…** for an edge to make it send your own shortcuts. (The ready-made **Switch tabs (Alt+Tab)** entry is fixed; its **Change the keys…** button turns it into Custom keys, starting from Alt+Tab.)

1. Pick a **preset**, or click **Record** next to *Slide right presses* and press the keys.
2. Do the same for the other direction.
3. Tick **Hold shared modifiers while sliding** for Alt+Tab-style pickers: the modifiers both shortcuts share (Alt) stay down until you lift your finger.

Your system keeps a few combinations to itself (Alt+Tab, anything with the Windows or Super key), so the Record button can't capture them. **Type them in the box instead.** Shortcut text looks like `Ctrl+Shift+Tab`, `Alt+Tab`, `Win+Ctrl+Right` (`Win` is the Super key on Linux; `Super` and `Meta` mean the same), `Ctrl+PageDown` or `F11`.

| Preset | Slide right / up | Slide left / down | Hold |
| --- | --- | --- | --- |
| Switch windows | `Alt+Tab` | `Alt+Shift+Tab` | yes |
| Switch browser tabs | `Ctrl+Tab` | `Ctrl+Shift+Tab` | no |
| Next / previous tab | `Ctrl+PageDown` | `Ctrl+PageUp` | no |
| Scroll | `PageUp` | `PageDown` | no |
| Arrow keys | `Right` | `Left` | no |
| Redo / undo | `Ctrl+Y` | `Ctrl+Z` | no |

## Per-app settings

On Windows, any edge, corner or gesture can do something else while a particular app is the window in front. In the settings window, choose **Add an app…** next to **Settings for**, and pick the app's program (for example `vlc.exe`). With that app chosen in the list, click a section on the map and tick **Different in vlc** to give it its own action. Sections with their own action for the chosen app have an orange outline; the rest follow the settings for all apps.

<p align="center">
  <img src="docs/images/per-app.png" alt="Settings for vlc: the bottom edge is set to Seek and ticked Different in vlc; the bottom-right corner and the four-finger swipe, also different there, have orange outlines" width="760">
</p>

Margin checks which app is in front when a slide or press starts, and a slide keeps those settings until you lift your finger, even when it switches to another app (as Alt+Tab does). On Linux, per-app settings in the file are kept but not used, because Wayland has no common way to tell which app is in front.

## Export and import

**Export…** saves all your settings to a file, as a backup, for another computer or for a friend. **Import…** replaces your settings with the ones in such a file. The buttons are in the settings window, and on Linux at the top of the settings page.

Settings can open apps and run commands, so before importing Margin lists the ones in the file. **Only import settings from someone you trust.** Your own settings are kept as `settings.before-import.json`, next to `settings.json`.

## Linux

Margin on Linux is a small background program (a systemd user service) plus a settings page in your browser. It works on Wayland and X11 alike, because it reads the touchpad and sends keys at the kernel level instead of talking to a display server. **This is the first Linux release (v0.4.0):** it is tested end to end with a virtual touchpad and in CI, but not yet across many real laptops and desktops, so bug reports are welcome.

```sh
margin settings      # open the settings page (it prints a private link and opens your browser)
margin --diag        # run in a terminal and print every touch frame and gesture
margin config-path   # where settings.json lives (~/.config/margin/settings.json)
systemctl --user status margin
```

**Requirements:** a touchpad that your system handles as a multitouch device (nearly every modern laptop; old "semi-MT" Synaptics pads aren't supported), and systemd for the automatic start (otherwise run `margin` yourself).

### Permissions

Margin needs to **read the touchpad** (`/dev/input/event*`, group `input`) and **create a virtual keyboard** (`/dev/uinput`). The installer does this with one `sudo` step: it adds a udev rule that gives the `input` group access to `/dev/uinput`, loads the `uinput` module at boot, and adds you to the `input` group. **Log out and back in once** afterwards. To do it by hand:

```sh
sudo groupadd -f input && sudo usermod -aG input "$USER"
echo 'KERNEL=="uinput", MODE="0660", GROUP="input", OPTIONS+="static_node=uinput"' | sudo tee /etc/udev/rules.d/60-margin-uinput.rules
echo uinput | sudo tee /etc/modules-load.d/margin-uinput.conf
sudo modprobe uinput && sudo udevadm control --reload-rules && sudo udevadm trigger
```

> Being in the `input` group lets any program you run read all your input devices, including the keyboard. Margin itself only opens devices that look like touchpads, and its code is small enough to check, but you should know what the group allows.

### What is different from Windows

| | Windows | Linux |
| --- | --- | --- |
| Start a slide | slide in from the edge, or press and slide | slide in from the edge only |
| Pointer while sliding | frozen | still moves (Margin only listens to the touchpad) |
| Corner presses | hidden from other apps | the press also clicks, wherever the pointer is |
| Brightness and volume | exact steps, Margin's own on-screen display | media keys: your desktop sets the step and shows its own display |
| Fine steps (Ctrl+Shift) | yes | not yet |
| Only while holding a key | yes | not yet |
| Switch virtual desktops | Ctrl+Win+Left/Right | Ctrl+Super+Left/Right; some desktops use other keys, so use Custom keys there |
| Settings | native window and tray icon | page in your browser, no tray icon |
| Per-app settings | yes | not yet: the settings for all apps are used |
| Turn off in full screen | yes | not yet |

`margin settings` only listens on `127.0.0.1` and every request needs a random key that is part of the link it prints, so other programs and web pages can't change your settings (they could otherwise add a "run a command" corner). Changes you make there are applied by the running program within a second.

## Settings file

Settings are saved automatically to `%APPDATA%\Margin\settings.json` on Windows and `~/.config/margin/settings.json` on Linux, so you can also edit them by hand (comments and trailing commas are allowed). The running program applies a saved change within a second. If the file has a mistake, Margin writes the error to its log, keeps a copy of your file as `settings.json.broken`, and carries on with the settings it already had (the defaults, if it was just starting). It won't write over your file until you change something in Margin. The format is the same on both. The example below is shortened: a `sections` list that leaves a zone out leaves it unassigned, so list every zone you want to keep.

```json
{
  "enabled": true,
  "activation": "slideIn",
  "speed": "medium",
  "edgeDepth": 0.10,
  "cornerSize": 0.15,
  "entryStrip": 0.04,
  "sections": {
    "left":  { "slide": "volume", "secondHalf": { "slide": "brightness" } },
    "right": { "slide": "brightness" },
    "top": {
      "slide": "custom",
      "forward": "Alt+Tab",
      "back": "Alt+Shift+Tab",
      "holdModifiers": true
    },
    "bottomRight": {
      "clicks": [
        { "do": "playPause" },
        { "do": "nextTrack" },
        { "do": "url", "value": "https://example.com" }
      ],
      "longPress": { "do": "lock" }
    }
  }
}
```

| Field | Meaning |
| --- | --- |
| `activation` | `slideIn` or `press`: whether edges need a click, unless a section's `needsClick` says otherwise (Windows) |
| `speed` | `slow`, `medium` or `fast` |
| `edgeDepth`, `cornerSize` | size of the edge strips and corner squares, as a fraction of the touchpad |
| `entryStrip` | slide-in mode: how close to the edge a finger must first appear |
| `sections` | `left`, `right`, `top`, `bottom` (use `slide`) and `topLeft`, `topRight`, `bottomLeft`, `bottomRight` (use `clicks` and `longPress`) |
| `slide` | `off`, `volume`, `brightness`, `seek`, `zoom`, `tabs`, `tracks`, `desktops`, `custom`, `scroll`, `actions` (runs the first of `clicks` for right / up, the second for left / down) |
| `clicks[].do` | `none`, `mute`, `playPause`, `nextTrack`, `prevTrack`, `screenshot`, `taskView`, `showDesktop`, `lock`, `notifications`, `windowLeft`, `windowRight`, `maximize`, `minimize`, `nextScreen`, `closeWindow`, `app`, `url`, `keys`, `command`, `several` |
| `clicks[].steps` | for `several`: the list of actions to run in order, each with `do` and `value`. `{ "do": "wait", "value": "500" }` waits 500 milliseconds (10 seconds at most) |
| `clicks[].value` | the app path, address, shortcut or command line for `app`, `url`, `keys` and `command`. An address without `https://`, like `youtube.com/watch?v=...`, gets it added |
| `threeFingerLeftRight`, `threeFingerUpDown`, `threeFingerTap` | in `sections`: the gestures with three fingers; the same with `fourFinger…` and `fiveFinger…`, and `…Pinch` for a pinch. With two fingers there are `twoFingerLeftRight` and `twoFingerTap`. Swipes and pinches use `slide`, taps use `clicks` and `longPress`. Left out: nothing |
| `repeat` | in a swipe with `tracks`, `desktops` or `custom`, or an edge or swipe with `actions`: `true` presses again and again while the fingers move; left out or `false`, one swipe presses once |
| `stepPercent` | in an edge, swipe or pinch: how far the fingers move for each step, in percent of the touchpad, from 1 to 50. Left out: follows `speed` |
| `holdMs` | how long to press or touch for `longPress`, in milliseconds, from 400 to 3000. Left out: 500 |
| `longPress` | the action for pressing and holding the corner, or resting the fingers, with the same `do` and `value` as a click |
| `needsClick` | in a section: `true` needs the touchpad to click, `false` works by touch (a tap for corners). Left out: edges follow `activation`, corners need a click |
| `reverse` | in a Scroll edge: `true` scrolls the other way (natural scrolling). Left out: `false` |
| `momentum` | in a Scroll edge: `false` stops scrolling as soon as the finger lifts. Left out: a quick flick keeps scrolling |
| `secondHalf` | in an edge: splits it in two. The edge's own settings then cover its top half (left and right edges) or left half (top and bottom edges); `secondHalf` holds the other half's `slide`, `forward`, `back`, `holdModifiers`, `reverse` and `momentum`. Left out: one action for the whole edge |
| `offInFullscreen` | `true`: Margin turns itself off while a full-screen app or game is in front (Windows). Left out: `false` |
| `hidePopup` | `true`: no on-screen display for brightness and seeking (Windows). Left out: `false` |
| `holdKey` | gestures work only while this key is held (Windows): `leftCtrl`, `rightCtrl`, `leftAlt`, `rightAlt`, `leftShift`, `rightShift`, `leftWin`, `rightWin`, `capsLock`, `menu`, `insert`, `scrollLock`, or `f13` to `f24`. Left out: no key needed |
| `apps` | per-app settings (Windows): a list of `{ "app": "vlc", "sections": { ... } }`. `app` is the program's name without `.exe`; its `sections` replace those sections while that app is in front |

## Troubleshooting

<details>
<summary><b>Nothing happens when I slide or press</b></summary>

- Windows: check that you have a precision touchpad (*Settings → Bluetooth & devices → Touchpad* says "Your PC has a precision touchpad"). Touchpads with an older, non-precision driver don't report finger positions to Windows, so Margin can't read them.
- Make sure Margin is on (Windows: the tray menu shows **On** ticked) and the edge or corner is assigned (assigned zones are tinted on the map).
- Windows: if **Works while holding** names a key, gestures only work while you hold it.
- Windows: tray menu → **Open log**, or run `margin.exe --diag` from a terminal. Linux: `margin --diag`, or `journalctl --user -u margin`. They show whether Margin sees your finger and what it decides.
</details>

<details>
<summary><b>A corner (often a top one) does nothing</b></summary>

Many touchpads only click near the bottom, so a top corner can't be pressed until it clicks. Select the corner and untick **Needs a click**: then a tap runs its action, and resting your finger still runs its hold action.
</details>

<details>
<summary><b>Linux: "cannot read /dev/input/event…" or "cannot create the virtual keyboard"</b></summary>

Margin lacks the permissions described under [Permissions](#permissions). Run the installer again, or do the manual steps, then **log out and back in**. `id` should list the `input` group, and `ls -l /dev/uinput` should show group `input` with `rw`.
</details>

<details>
<summary><b>Linux: keys are sent but nothing happens in some apps</b></summary>

Margin sends real key events through a virtual keyboard, so the app or desktop decides what they do. Brightness and volume use the media keys, so they work if your desktop reacts to those keys. Window and desktop switching depend on your desktop's own shortcuts; set the keys you want under **Custom keys…**.
</details>

<details>
<summary><b>Brightness says "not available" (Windows)</b></summary>

Brightness uses Windows' built-in display interface, which only exists for a laptop's own screen. External monitors and most desktop PCs don't have it.
</details>

<details>
<summary><b>Slides start when I only meant to move the pointer</b></summary>

Make the edge smaller with the **Edge size** slider, switch to **Press the edge until it clicks** (Windows), or turn that edge off by setting it to *Nothing*.
</details>

<details>
<summary><b>It doesn't work in one particular app (Windows)</b></summary>

Windows doesn't let a normal program send keys to an app that runs **as administrator**. Run Margin as administrator too, or use it with that app closed. Some players use different shortcuts for seeking, so try *Custom keys* for the bottom edge.
</details>

<details>
<summary><b>The Record button won't capture Alt+Tab (or Win/Super combos)</b></summary>

The system handles those combinations before any program sees them. Type the text into the box instead, for example `Alt+Tab`.
</details>

<details>
<summary><b>Another touchpad utility reacts to the same edges</b></summary>

Some vendor touchpad tools (Synaptics, ELAN, Lenovo, ASUS and similar) have their own edge features. If both react, turn one of them off.
</details>

## How it works

- **Windows:** Raw Input for the HID digitizer usage page `0x0D` / touchpad `0x05`, parsed with `HidP_*`, so it keeps working while other windows have focus. A `WH_MOUSE_LL` hook hides edge clicks and freezes the pointer. A `WH_KEYBOARD_LL` hook watches for one key, only if you set gestures to [work while holding it](#only-while-holding-a-key). `SendInput` sends keys. Brightness goes through WMI on a background thread. The settings window, tray icon and on-screen display are plain Win32 with per-monitor DPI awareness.
- **Linux:** the touchpad is read from `/dev/input/event*` (evdev multitouch protocol B). Keys, media keys and the mouse wheel are sent through virtual `uinput` devices. A tiny local web server serves the settings page.
- **Shared:** the settings, the touchpad geometry and the whole gesture engine are the same code on both systems.

No network access, no telemetry. Margin only reads the touchpad and writes your settings and a small log file.

## Build and test

```sh
cargo build --release      # target/release/margin  (margin.exe on Windows)
cargo test                 # unit tests: settings, geometry, shortcuts, the gesture engine, the evdev parser...
```

Tests that use real hardware or the registry are marked `#[ignore]` and run on request (Windows):

```powershell
cargo test brightness_write -- --ignored --nocapture   # nudges the panel by 1 %, reads it back, restores it
cargo test startup_round_trip -- --ignored             # writes and removes the "start with Windows" value
```

On Linux, `tools/linux-e2e.py` runs the real daemon against a **fake touchpad** created through uinput, performs finger gestures and checks the key events that come out (volume, Alt held through a slide, corner presses, settings reload, custom keys, swipes, taps, holds and pinches with several fingers). It needs root and a kernel with uinput, and a desktop would also see the fake touchpad, so use a VM, container or WSL:

```sh
cargo build --release && sudo python3 tools/linux-e2e.py target/release/margin
```

Everything runs on one thread per program (Windows: one message loop; Linux: one `poll` loop). The gesture logic has no OS calls in it, so it is unit-tested without a touchpad.

| Module | Role |
| --- | --- |
| `settings.rs`, `geometry.rs` | settings model and JSON; where each edge and corner sits on the pad |
| `engine.rs` | the gesture state machine; turns touch frames and clicks into effects (pure, tested) |
| `keys.rs` | shortcut parsing and key codes; `SendInput` on Windows |
| `touchpad/evdev.rs`, `touchpad/tracker.rs` | evdev event parser (pure, tested on every OS); fingers and button state |
| `touchpad/raw.rs`, `hook.rs`, `brightness.rs`, `hud.rs`, `tray.rs`, `ui/`, `app.rs`, ... | Windows: Raw Input, mouse hook, WMI, on-screen display, tray, settings window |
| `linux/` | Linux: device discovery, daemon loop, uinput output, corner actions, settings web server and page |

`build.rs` embeds the Windows manifest (per-monitor DPI, visual styles), version info and an icon generated from the same drawing code the tray uses. A [GitHub Actions workflow](.github/workflows/build.yml) tests on Linux and Windows for every push and pull request. When `version` in `Cargo.toml` changes on `main`, it also builds the release binaries (including Linux arm64), tags the version and publishes the release.

Versions up to 0.2.1 were written in C# on .NET 8. That code is still in the git history and in the [v0.2.1 tag](../../tree/v0.2.1); the Rust version reads and writes the same `settings.json`.

## Related projects

Margin is not the only app that uses touchpad edges. If it doesn't fit your needs, these are worth a look:

- [Brim](https://github.com/joelgjojo/brim): edge controls for the Mac trackpad, with a Windows beta.
- [EdgeSlide](https://github.com/puttingpixelstogether-ops/edgeslide): Windows tray app that turns the left and right touchpad edges into brightness and volume sliders.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

Windows releases are built from this repository by the [release workflow](.github/workflows/build.yml) and signed there; nothing is signed by hand. Setup and checks are in [docs/signing.md](docs/signing.md).

- Committers and reviewers: [arxhr007](https://github.com/arxhr007)
- Approvers: [arxhr007](https://github.com/arxhr007)

Privacy: this program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

## Contributing

Bug reports from real laptops help most, since touchpads differ a lot. See [CONTRIBUTING.md](CONTRIBUTING.md) for what to include in a report and how to build, test and send changes. Everyone taking part is expected to follow the [code of conduct](CODE_OF_CONDUCT.md).

## License

MIT. See [LICENSE](LICENSE).
