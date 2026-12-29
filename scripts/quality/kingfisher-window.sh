#!/usr/bin/env bash
# Starts the built app on a virtual X display and closes its window again. `main` has no unit test,
# and a process that merely keeps running proves nothing: without a display GPUI opens an invisible
# window and reports success.
# Usage: xvfb-run -a scripts/quality/kingfisher-window.sh <binary>
set -euo pipefail

binary=$1
unset WAYLAND_DISPLAY

"$binary" &
app=$!
trap 'kill "$app" 2>/dev/null || true' EXIT

window=
for _ in $(seq 60); do
  window=$(xdotool search --onlyvisible --name '^Kingfisher$' | head -n 1) || true
  [ -n "$window" ] && break
  kill -0 "$app" 2>/dev/null || { echo "the app ended before it showed a window"; exit 1; }
  sleep 0.5
done
[ -n "$window" ] || { echo "no visible Kingfisher window after 30 seconds"; exit 1; }

# There is no window manager on this display, so the close request goes to the window itself.
python3 -I - "$window" <<'PY'
import ctypes as c
import sys


class ClientMessage(c.Structure):
    _fields_ = [
        ("type", c.c_int),
        ("serial", c.c_ulong),
        ("send_event", c.c_int),
        ("display", c.c_void_p),
        ("window", c.c_ulong),
        ("message_type", c.c_ulong),
        ("format", c.c_int),
        ("data", c.c_long * 5),
    ]


class Event(c.Union):
    _fields_ = [("client", ClientMessage), ("padding", c.c_long * 24)]


x11 = c.CDLL("libX11.so.6")
x11.XOpenDisplay.restype = c.c_void_p
x11.XInternAtom.restype = c.c_ulong
x11.XInternAtom.argtypes = [c.c_void_p, c.c_char_p, c.c_int]
x11.XSendEvent.argtypes = [c.c_void_p, c.c_ulong, c.c_int, c.c_long, c.c_void_p]
x11.XSync.argtypes = [c.c_void_p, c.c_int]

CLIENT_MESSAGE = 33
display = x11.XOpenDisplay(None)
window = int(sys.argv[1])
event = Event()
event.client.type = CLIENT_MESSAGE
event.client.window = window
event.client.format = 32
event.client.message_type = x11.XInternAtom(display, b"WM_PROTOCOLS", 0)
event.client.data[0] = x11.XInternAtom(display, b"WM_DELETE_WINDOW", 0)
x11.XSendEvent(display, window, 0, 0, c.byref(event))
x11.XSync(display, 0)
PY

for _ in $(seq 20); do
  if ! kill -0 "$app" 2>/dev/null; then
    wait "$app"
    echo "the window opened and the app ended after closing it"
    exit 0
  fi
  sleep 0.5
done
echo "the app still runs 10 seconds after its window was closed"
exit 1
