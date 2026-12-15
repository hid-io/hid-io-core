# HID-IO Keystone Analog, Settings, Audio & Backlit Movie Wire Contract (v1)

This specification defines versioned HID-IO command IDs `0x0060..0x0065` (analog
capabilities, health, staged settings transactions, bounded sequenced telemetry,
and built-in key sounds) and `0x0070..0x0073` (generic backlit movie streaming).
All existing HID-IO IDs (`0x0000..0x0051`) remain unchanged and compatible.

## Bandwidth Budget (USB 2.0 Full-Speed, 64-byte Interrupt Endpoint @ 1 ms)

- Raw theoretical full-matrix stream (108 keys × 2 B × 1,000 Hz = 216 kB/s) exceeds 64 kB/s.
- **Analog telemetry (`0x0064`):** Bounded to at most `12` subscribed keys per frame
  (`12`-byte header + `12 × 4 = 48` bytes = **60 bytes**, fitting in one 64-byte HID-IO packet).
  Starts with a `FLAG_FULL_SNAPSHOT` frame on subscribe and loss recovery; drops/coalesces
  stale frames under congestion while incrementing `dropped_frames`.
- **Priority order:** USB control > keyboard Boot/NKRO releases > settings ACKs > optional telemetry & movies.
- **Backlit movies (`0x0072`):** Max `48` pixel bytes per chunk (`16` RGB8 pixels); 115 RGB pixels
  = 8 chunks + 1 `MoviePresent` = 9 packets/frame → ~270 packets/s at 30 FPS (~17 kB/s, < 30% of bus).

## Command Table

| ID | Name | Direction | Purpose |
| --- | --- | --- | --- |
| `0x0060` | `AnalogCapabilities` | Host → Dev | Versioned negotiation (`v1`), variant, layout (`PA29/PA30`), runtime, limits, feature bitmask, DFU PID |
| `0x0061` | `AnalogHealth` | Host → Dev | Per-key fault masks, MCU temp (`current/min/max/baseline`), recalibration trigger |
| `0x0062` | `SettingsTransaction` | Host → Dev | Reliable `ReadActive`, `Stage*`, `Validate`, `Apply`, `Commit`, `Cancel`, `ResetScope` |
| `0x0063` | `AnalogTelemetryControl` | Host → Dev | Bounded key subscription (`<= 12` switch IDs), epoch bump, snapshot request |
| `0x0064` | `AnalogTelemetryFrame` | Dev → Host | Lossy sequenced telemetry (`epoch`, `seq`, `device_time_ms`, `flags`, `dropped`, `(sw, travel)[]`) |
| `0x0065` | `AudioControl` | Host → Dev | Built-in percussive sound state, config (`muted`, `volume`, `preset`), one-shot preview |
| `0x0070` | `MovieCapabilities` | Host → Dev | Topology rev, pixel count, format (`Rgb8`/`Mono8`/`ZoneRgb8`/`GlobalMono8`), chunk/depth/FPS limits |
| `0x0071` | `MovieSession` | Host → Dev | Negotiated session `Start`, `Stop`, `Status` (credits, drops, idle timeout) |
| `0x0072` | `MovieChunk` | Host → Dev | Staged chunk (`session_id`, `frame_seq`, `pixel_offset`, `pixel_count`, `base_frame_seq`, bytes) |
| `0x0073` | `MoviePresent` | Host → Dev | Atomic commit of complete `frame_seq` at next LED frame boundary |

## Golden Vector (`0x0060` Fullsize RMK v1 ANSI)

- Request: `[0x01]`
- Reply (24 bytes):
  `00 01 01 01 00 02 01 00 73 00 a0 0f 28 00 0c 04 ff 01 00 00 26 00 00 00`
  (status=`Ok`, proto=`1`, schema=`1`, variant=`Fullsize(1)`, layout=`ANSI(0)`, runtime=`RMK(2)`,
  switch_map_rev=`1`, max_scancode=`115`, full_scale=`4000`, min_hysteresis=`40`,
  max_telemetry_keys=`12`, audio_presets=`4`, flags=`0x000001ff`, dfu_pid=`0x0026`).


## Host-Streamed Audio (`0x0065` Subcommands `0x04..0x07`)

Devices advertising `cap_flags::AUDIO_HOST_STREAM` (`1 << 9`) accept real-time PCM audio streamed from a host HID-IO application (e.g., event chimes, notifications, custom clips) mixed with local key sounds:

| Subcommand | Code | Payload | Reply |
|---|---|---|---|
| `StreamStart` | `0x04` | `[ver, 0x04, rate_lo, rate_hi, fmt, gain]` (`rate` ∈ `{11025, 22050, 44100}`, `fmt`: `1=PcmU8`, `2=PcmS8`) | `[status]` |
| `StreamChunk` | `0x05` | `[ver, 0x05, pcm_bytes...]` (up to 48 bytes per packet) | `[status, accepted_lo, accepted_hi, free_lo, free_hi]` |
| `StreamStop` | `0x06` | `[ver, 0x06]` | `[status]` |
| `StreamStatus` | `0x07` | `[ver, 0x07]` | `[status, active, rate_lo, rate_hi, fmt, gain, queued_lo, queued_hi, free_lo, free_hi]` |

## Supported Input Club & Hexgears Backlit / LCD Movie Targets (`0x0070..0x0073`)

| Target (`MovieBoardId`) | Topology / Driver | Pixel Format | Pixels / Bytes | Grid | Max FPS |
|---|---|---|---|---|---|
| Keystone Fullsize | `RgbMatrix` (2× IS31FL3743B) | `Rgb8 (1)` | 115 | 22×6 | 60 |
| Keystone TKL | `RgbMatrix` (2× IS31FL3743B) | `Rgb8 (1)` | 94 | 18×6 | 60 |
| Input Club Kira | `RgbMatrix` (2× IS31FL3733) | `Rgb8 (1)` | 125 (99 keys + 26 underglow) | 19×6 | 45 |
| Hexgears Gemini Dawn/Dusk | `RgbMatrix` (2× IS31FL3733) | `Rgb8 (1)` | 119 (87 keys + 32 underglow) | 17×6 | 45 |
| Input Club K-Type | `RgbMatrix` (2× IS31FL3733) | `Rgb8 (1)` | 119 (87 keys + 32 underglow) | 17×6 | 30 |
| Input Club WhiteFox | `MonoMatrix` (IS31FL3731) | `Mono8 (2)` | 68 | 16×5 | 30 |
| Infinity 60% LED | `MonoMatrix` (IS31FL3731) | `Mono8 (2)` | 61 | 15×5 | 30 |
| Infinity ErgoDox Switch Backlight | `MonoMatrix` (IS31FL3731) | `Mono8 (2)` | 38 / half | 9×5 | 30 |
| Infinity ErgoDox ST7565R LCD | `MonoLcd` (ST7565R) | `Mono1BitPage (5)` | 512 B (128×32, 4 pages) | 128×32 | 30 |
| Infinity ErgoDox Dual LCD | `MonoLcd` (2× ST7565R) | `Mono1BitPage (5)` | 1024 B (256×32, 4 pages) | 256×32 | 20 |
| Infinity ErgoDox LCD Backlight | `ZoneRgb` | `ZoneRgb8 (3)` | 1 RGB zone / half | 1×1 | 30 |


### Per-Frame LCD RGB Backlight Color (`0x0073 MoviePresent` Optional Trailer)

Displays with an independent RGB backlight (such as the Infinity ErgoDox `ST7565R`
LCD, whose backlight is driven by three 16-bit `FTM0` PWM channels — 48-bit RGB16)
advertise `backlight_color_bits = 48` (or `24` for RGB8) in `0x0070 MovieCapabilities`
byte 14 (`MovieCapabilitiesReply::backlight_color_bits`).

`0x0073 MoviePresent` supports an optional trailing color block so the pixel buffer
and backlight color update **atomically** on the same frame:

| Trailer Format Tag (`payload[5]`) | Total `0x0073` Length | Payload Layout |
|---|---|---|
| *(omitted)* | 5 bytes | `[ver, sid_lo, sid_hi, frame_lo, frame_hi]` (keeps previous backlight color) |
| `1` (`Rgb8`, 24-bit) | 9 bytes | `[..., 1, r, g, b]` (expanded to 16-bit PWM via `c * 257`) |
| `2` (`Rgb16`, 48-bit native) | 12 bytes | `[..., 2, r_lo, r_hi, g_lo, g_hi, b_lo, b_hi]` (direct `FTM0_C0V..C2V` PWM) |
| `3` (`DualRgb8`) | 12 bytes | `[..., 3, l_r, l_g, l_b, r_r, r_g, r_b]` (independent left/right 24-bit colors) |
| `4` (`DualRgb16`) | 18 bytes | `[..., 4, l_r..l_b (6B), r_r..r_b (6B)]` (independent left/right 48-bit colors) |
