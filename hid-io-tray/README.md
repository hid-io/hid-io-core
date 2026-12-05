# HID-IO Tray

Build with `cargo build --locked --release` from this directory. Launch
`hid-io-tray` in a desktop session or run `hid-io-tray --list` without a
desktop. Use **Refresh devices** to read firmware versions of discovered devices. Use `--optical` with compatible firmware to query its optical ADC. The app communicates directly with HID-IO devices. If a
daemon is already reading the same interface, stop it before using the
direct tray diagnostics.

The tray uses native menus on Windows and macOS and needs a desktop with
a StatusNotifierItem host on Linux. Linux access requires permissions on
the HID-IO interface. The virtual-device relay also needs the running
kernel's `uhid` module and permission to open `/dev/uhid`.

## Virtual input on Linux

Select **Start virtual devices**, or run `hid-io-tray --relay` for a
headless test. An explicitly enabled relay accepts a single HID-IO device
and registers separate USB-bus UHID keyboard, mouse and joystick devices.
Windows and macOS currently provide tray discovery and diagnostics.

The relay accepts single-report HID-IO NaData with these payloads:

| Command | Payload |
|---|---|
| `0x40` keyboard | Eight-byte boot report with modifiers, reserved byte, and six usages |
| `0x42` mouse | Button mask and signed 8-bit X, Y, and wheel |
| `0x43` joystick | Four signed little-endian 16-bit axes and a 16-bit button mask |

The relay keeps all device handles open. Its input path uses a blocking
HID read and a direct UHID write. It bypasses the tray refresh loop and RPC.

## Paired latency test

Use firmware with an explicit HID-IO test command that emits the same
synthetic F13 transition on its native USB keyboard and on HID-IO command
`0x40`. Start the relay, then run the harness with the native evdev and
vendor HID device paths:

```sh
python3 tools/latency-linux.py --native-device /dev/input/eventN \
  --hidio-device /dev/hidrawN --csv latency.csv
```

Both endpoints use kernel evdev timestamps on the same monotonic clock.
The absolute figures include the host-to-device trigger. The paired
difference subtracts the common trigger time. Use `--native-only` to
verify the trigger and native endpoint separately.

## Platform qualification

CI builds and launches the native tray on Windows, Linux, and macOS with
`cargo build --locked --features qualification`. The qualification opens
the icon, verifies its menu entries, refreshes HID discovery, and verifies
the quit action. Linux runs inside a private D-Bus session and asserts
that the tray registered with a StatusNotifierWatcher.

For release qualification in a desktop session, open the tray menu,
click **Refresh devices** with the device unplugged and plugged in, and
click **Quit HID-IO** to verify the icon disappears. On Linux with UHID
permissions, also start the relay, verify the three input devices appear,
and stop the relay to verify they disappear. The CI qualification exercises
native tray APIs and dispatcher actions without automating desktop clicks
or requiring physical USB hardware.
