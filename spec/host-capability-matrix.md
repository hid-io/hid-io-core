# Cross-Platform HID-IO Host Capability Matrix

This document defines the supported host capabilities, platform backends, and
verification gates for Keystone and HID-IO keyboards across **Linux**, **Windows**,
and **macOS**.

| Capability | Linux | Windows | macOS | Notes |
| :--- | :--- | :--- | :--- | :--- |
| **USB HID-IO discovery & transport (`0xFF1C / 0x1100`)** | Supported (`hidapi` / `hidraw` + udev rule) | Supported (`hidapi` Windows native) | Supported (`hidapi` IOHIDManager) | Shared transport in `hid-io-tray` & `keystone-cli` |
| **Analog capabilities, health, recalibration (`0x0060`, `0x0061`)** | Verified (live SAM4SD32C + CI sim) | Supported (shared Rust core) | Supported (shared Rust core) | Identical wire contract across OSes |
| **Actuation & audio settings (`0x0062`, `0x0065`) + Staged/Applied/Saved UI** | Verified (live SAM4SD32C + CI sim) | Supported (shared Rust core) | Supported (shared Rust core) | Volatile `Apply` vs flash `Commit` |
| **Live analog telemetry monitor (`0x0063`, `0x0064`)** | Verified (live SAM4SD32C + CI sim) | Supported (shared Rust core) | Supported (shared Rust core) | ≤12 keys/frame, drop counter + snapshot recovery |
| **HID-IO backlit movie player (`0x0070..0x0073`)** | Verified (`keystone_movie_player.py` + CI) | Supported (CLI + `hidapi`) | Supported (CLI + `hidapi`) | Optional `ffmpeg` for local video files |
| **Board-matched signed DFU verification (`KIIBLD01`) & handoff (`0x0016`)** | Verified (live SAM4SD32C + CI sim) | Supported (`keystone-cli dfu-verify`) | Supported (`keystone-cli dfu-verify`) | Refuses `KSTK` on `KSFS` and vice versa |
| **Virtual Keyboard / Mouse / Analog Gamepad sink** | Verified (`uhid-virt` `/dev/uhid` in `hid-io-tray`) | Gated (requires ViGEmBus / virtual HID driver install) | Gated (requires DriverKit virtual HID entitlement) | Mapper (`AnalogGamepadMapper`) runs cross-platform; OS virtual sink cleanly gated & neutralizes on disconnect/sleep |
| **Application-aware profile switching (`ProfileManager`)** | X11/Wayland foreground watcher + manual override | Win32 `GetForegroundWindow` + manual override | NSWorkspace active app + manual override | Priority: Manual override > Foreground app > Default; volatile `Apply` only |
| **Creative-app continuous analog adapter** | Supported (`CreativeControlAdapter` JSON/OSC stream) | Supported | Supported | Targets Blender / Krita / DaVinci / OBS local scripts |
| **OpenRGB compatibility** | Compatible via direct HID-IO RGB plugin or `0x0070..0x0073` bridge | Compatible | Compatible | Native HID-IO movies coexist cleanly with OpenRGB effects |

## Tray & CLI Usage

```sh
# Headless simulator test (no hardware required)
cargo run --manifest-path hid-io-tray/Cargo.toml --bin keystone-cli -- --simulate fullsize capabilities
cargo run --manifest-path hid-io-tray/Cargo.toml --bin keystone-cli -- --simulate fullsize settings-set 1500 1200 --commit
cargo run --manifest-path hid-io-tray/Cargo.toml --bin keystone-cli -- --simulate fullsize monitor 1 45 65

# Live USB Keystone hardware
cargo run --manifest-path hid-io-tray/Cargo.toml --bin keystone-cli -- enumerate
cargo run --manifest-path hid-io-tray/Cargo.toml --bin keystone-cli -- capabilities
cargo run --manifest-path hid-io-tray/Cargo.toml --bin keystone-cli -- audio-preview 4
```
