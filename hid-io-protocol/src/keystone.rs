// Copyright 2026 Input Club / Kiibohd Contributors
//
// Licensed under the Apache License, Version 2.0, <LICENSE-APACHE or
// http://apache.org/licenses/LICENSE-2.0> or the MIT license <LICENSE-MIT or
// http://opensource.org/licenses/MIT>, at your option. This file may not be
// copied, modified, or distributed except according to those terms.

//! Versioned HID-IO wire contract (`0x0060..0x0065` analog/settings/audio and
//! `0x0070..0x0073` generic backlit movies) plus a headless simulated Keystone
//! device transport for host/CLI/CI testing.

use heapless::Vec;

/// Current Keystone/Analog HID-IO extension protocol version.
pub const KEYSTONE_PROTOCOL_VERSION: u8 = 1;

/// Current firmware settings schema version.
pub const SETTINGS_SCHEMA_VERSION: u8 = 1;

/// Maximum switch IDs in a single telemetry subscription (fits 64-byte USB HID-IO framing
/// within 1 kHz / 64 B/ms full-speed bandwidth budget alongside keyboard, Vial, and control).
pub const MAX_TELEMETRY_SUBSCRIBED_KEYS: usize = 12;

/// Maximum pixel bytes carried in a single MovieChunk command payload.
pub const MAX_MOVIE_CHUNK_BYTES: usize = 48;

/// Maximum PCM audio bytes carried in a single `0x0065` StreamChunk payload.
pub const MAX_AUDIO_STREAM_CHUNK_BYTES: usize = 48;

/// Explicit status codes returned by all versioned Keystone and Movie commands.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum StatusCode {
    Ok = 0x00,
    UnsupportedVersion = 0x01,
    InvalidParameter = 0x02,
    OutOfRange = 0x03,
    InsufficientHysteresis = 0x04,
    NotSupported = 0x05,
    Busy = 0x06,
    StorageError = 0x07,
    InvalidSession = 0x08,
    IncompleteFrame = 0x09,
    StaleFrame = 0x0A,
}

impl TryFrom<u8> for StatusCode {
    type Error = ();
    fn try_from(v: u8) -> Result<Self, ()> {
        match v {
            0x00 => Ok(Self::Ok),
            0x01 => Ok(Self::UnsupportedVersion),
            0x02 => Ok(Self::InvalidParameter),
            0x03 => Ok(Self::OutOfRange),
            0x04 => Ok(Self::InsufficientHysteresis),
            0x05 => Ok(Self::NotSupported),
            0x06 => Ok(Self::Busy),
            0x07 => Ok(Self::StorageError),
            0x08 => Ok(Self::InvalidSession),
            0x09 => Ok(Self::IncompleteFrame),
            0x0A => Ok(Self::StaleFrame),
            _ => Err(()),
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum BoardVariant {
    KeystoneFullsize = 1,
    KeystoneTkl = 2,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum PhysicalLayout {
    Ansi = 0,
    Iso = 1,
    Jis = 2,
    Unknown = 3,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum FirmwareRuntime {
    Rtic = 1,
    Rmk = 2,
}

/// Capability feature flags advertised in `h0060` (`AnalogCapabilities`).
pub mod cap_flags {
    pub const MANUAL_ACTUATION: u32 = 1 << 0;
    pub const DEPTH_CROSSINGS: u32 = 1 << 1;
    pub const PEAK_INTENT: u32 = 1 << 2;
    pub const TELEMETRY_STREAM: u32 = 1 << 3;
    pub const AUDIO_SOUNDS: u32 = 1 << 4;
    pub const ADAPTIVE_TYPING: u32 = 1 << 5;
    pub const RGB_MOVIES: u32 = 1 << 6;
    pub const SIGNED_DFU_HANDOFF: u32 = 1 << 7;
    pub const VIAL_DYNAMIC_KEYMAP: u32 = 1 << 8;
    pub const AUDIO_HOST_STREAM: u32 = 1 << 9;
}

/// `h0060` AnalogCapabilities response (24 bytes, little-endian).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapabilitiesReply {
    pub status: StatusCode,
    pub protocol_version: u8,
    pub schema_version: u8,
    pub variant: u8,
    pub layout: u8,
    pub runtime: u8,
    pub switch_map_rev: u16,
    pub max_scancode: u16,
    pub full_scale: u16,
    pub min_hysteresis: u16,
    pub max_telemetry_keys: u8,
    pub audio_preset_count: u8,
    pub feature_flags: u32,
    pub dfu_pid: u16,
    pub reserved: u16,
}

impl CapabilitiesReply {
    pub const WIRE_LEN: usize = 24;

    pub fn encode(&self) -> [u8; Self::WIRE_LEN] {
        let mut out = [0u8; Self::WIRE_LEN];
        out[0] = self.status as u8;
        out[1] = self.protocol_version;
        out[2] = self.schema_version;
        out[3] = self.variant;
        out[4] = self.layout;
        out[5] = self.runtime;
        out[6..8].copy_from_slice(&self.switch_map_rev.to_le_bytes());
        out[8..10].copy_from_slice(&self.max_scancode.to_le_bytes());
        out[10..12].copy_from_slice(&self.full_scale.to_le_bytes());
        out[12..14].copy_from_slice(&self.min_hysteresis.to_le_bytes());
        out[14] = self.max_telemetry_keys;
        out[15] = self.audio_preset_count;
        out[16..20].copy_from_slice(&self.feature_flags.to_le_bytes());
        out[20..22].copy_from_slice(&self.dfu_pid.to_le_bytes());
        out[22..24].copy_from_slice(&self.reserved.to_le_bytes());
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, StatusCode> {
        if bytes.len() < Self::WIRE_LEN {
            return Err(StatusCode::InvalidParameter);
        }
        Ok(Self {
            status: StatusCode::try_from(bytes[0]).map_err(|_| StatusCode::InvalidParameter)?,
            protocol_version: bytes[1],
            schema_version: bytes[2],
            variant: bytes[3],
            layout: bytes[4],
            runtime: bytes[5],
            switch_map_rev: u16::from_le_bytes([bytes[6], bytes[7]]),
            max_scancode: u16::from_le_bytes([bytes[8], bytes[9]]),
            full_scale: u16::from_le_bytes([bytes[10], bytes[11]]),
            min_hysteresis: u16::from_le_bytes([bytes[12], bytes[13]]),
            max_telemetry_keys: bytes[14],
            audio_preset_count: bytes[15],
            feature_flags: u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
            dfu_pid: u16::from_le_bytes([bytes[20], bytes[21]]),
            reserved: u16::from_le_bytes([bytes[22], bytes[23]]),
        })
    }
}

/// `h0062` SettingsTransaction opcodes.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsOp {
    ReadActive = 0x01,
    StageDefaultThresholds = 0x02,
    StageKeyOverride = 0x03,
    ClearKeyOverride = 0x04,
    StageAudioConfig = 0x05,
    StageAdaptiveMode = 0x06,
    Validate = 0x10,
    Apply = 0x11,
    Commit = 0x12,
    Cancel = 0x13,
    ResetScope = 0x14,
}

impl TryFrom<u8> for SettingsOp {
    type Error = ();
    fn try_from(v: u8) -> Result<Self, ()> {
        match v {
            0x01 => Ok(Self::ReadActive),
            0x02 => Ok(Self::StageDefaultThresholds),
            0x03 => Ok(Self::StageKeyOverride),
            0x04 => Ok(Self::ClearKeyOverride),
            0x05 => Ok(Self::StageAudioConfig),
            0x06 => Ok(Self::StageAdaptiveMode),
            0x10 => Ok(Self::Validate),
            0x11 => Ok(Self::Apply),
            0x12 => Ok(Self::Commit),
            0x13 => Ok(Self::Cancel),
            0x14 => Ok(Self::ResetScope),
            _ => Err(()),
        }
    }
}

/// Reset scope for `SettingsOp::ResetScope`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetScope {
    UserSettings = 1,
    AdaptiveStats = 2,
    Calibration = 3,
    AllFirmwareSettings = 4,
}

/// `h0064` Sequenced analog telemetry frame (12-byte header + N * 4-byte `(switch_id, travel)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelemetryFrame {
    pub epoch: u16,
    pub sequence: u16,
    pub device_time_ms: u32,
    pub flags: u8,
    pub reserved: u8,
    pub dropped_frames: u16,
    pub samples: Vec<(u16, u16), MAX_TELEMETRY_SUBSCRIBED_KEYS>,
}

impl TelemetryFrame {
    pub const FLAG_FULL_SNAPSHOT: u8 = 1 << 0;
    pub const FLAG_DELTA: u8 = 1 << 1;
    pub const HEADER_LEN: usize = 12;

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, StatusCode> {
        let needed = Self::HEADER_LEN + self.samples.len() * 4;
        if out.len() < needed {
            return Err(StatusCode::OutOfRange);
        }
        out[0..2].copy_from_slice(&self.epoch.to_le_bytes());
        out[2..4].copy_from_slice(&self.sequence.to_le_bytes());
        out[4..8].copy_from_slice(&self.device_time_ms.to_le_bytes());
        out[8] = self.flags;
        out[9] = self.samples.len() as u8;
        out[10..12].copy_from_slice(&self.dropped_frames.to_le_bytes());
        for (i, &(sw, travel)) in self.samples.iter().enumerate() {
            let off = Self::HEADER_LEN + i * 4;
            out[off..off + 2].copy_from_slice(&sw.to_le_bytes());
            out[off + 2..off + 4].copy_from_slice(&travel.to_le_bytes());
        }
        Ok(needed)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, StatusCode> {
        if bytes.len() < Self::HEADER_LEN {
            return Err(StatusCode::InvalidParameter);
        }
        let count = bytes[9] as usize;
        if count > MAX_TELEMETRY_SUBSCRIBED_KEYS || bytes.len() < Self::HEADER_LEN + count * 4 {
            return Err(StatusCode::InvalidParameter);
        }
        let mut samples = Vec::new();
        for i in 0..count {
            let off = Self::HEADER_LEN + i * 4;
            let sw = u16::from_le_bytes([bytes[off], bytes[off + 1]]);
            let travel = u16::from_le_bytes([bytes[off + 2], bytes[off + 3]]);
            let _ = samples.push((sw, travel));
        }
        Ok(Self {
            epoch: u16::from_le_bytes([bytes[0], bytes[1]]),
            sequence: u16::from_le_bytes([bytes[2], bytes[3]]),
            device_time_ms: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
            flags: bytes[8],
            reserved: 0,
            dropped_frames: u16::from_le_bytes([bytes[10], bytes[11]]),
            samples,
        })
    }
}

/// `h0065` Audio control & host-streamed PCM subcommands.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum AudioSubcmd {
    GetState = 0x01,
    SetConfig = 0x02,
    Preview = 0x03,
    /// Start or reset a host-streamed PCM audio session:
    /// `[ver, 0x04, rate_lo, rate_hi, format, gain]`.
    StreamStart = 0x04,
    /// Push PCM sample bytes into the device audio ring buffer:
    /// `[ver, 0x05, pcm_bytes...]`.
    StreamChunk = 0x05,
    /// Stop an active host-streamed PCM audio session immediately: `[ver, 0x06]`.
    StreamStop = 0x06,
    /// Query host PCM stream buffer fill & error counters: `[ver, 0x07]`.
    StreamStatus = 0x07,
}

impl TryFrom<u8> for AudioSubcmd {
    type Error = ();
    fn try_from(v: u8) -> Result<Self, ()> {
        match v {
            0x01 => Ok(Self::GetState),
            0x02 => Ok(Self::SetConfig),
            0x03 => Ok(Self::Preview),
            0x04 => Ok(Self::StreamStart),
            0x05 => Ok(Self::StreamChunk),
            0x06 => Ok(Self::StreamStop),
            0x07 => Ok(Self::StreamStatus),
            _ => Err(()),
        }
    }
}

/// Wire sample encoding for `h0065` host-streamed PCM audio.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum AudioStreamFormat {
    /// Unsigned 8-bit PCM (`0..=255`, centered at `128`).
    PcmU8 = 1,
    /// Signed 8-bit PCM (`-128..=127`, centered at `0`).
    PcmS8 = 2,
}

impl TryFrom<u8> for AudioStreamFormat {
    type Error = ();
    fn try_from(v: u8) -> Result<Self, ()> {
        match v {
            1 => Ok(Self::PcmU8),
            2 => Ok(Self::PcmS8),
            _ => Err(()),
        }
    }
}

/// Movie pixel format advertised in `h0070` (`MovieCapabilities`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum MoviePixelFormat {
    Rgb8 = 1,
    Mono8 = 2,
    ZoneRgb8 = 3,
    GlobalMono8 = 4,
    /// Page-packed 1-bit graphic monochrome LCD (e.g. Infinity ErgoDox ST7565R 128x32).
    Mono1BitPage = 5,
}

/// All Input Club and Hexgears backlit & LCD keyboard targets supported by
/// the generic HID-IO movie protocol (`0x0070..=0x0073`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum MovieBoardId {
    KeystoneFullsize = 1,
    KeystoneTkl = 2,
    Kira = 3,
    HexgearsGemini = 4,
    KType = 5,
    WhiteFox = 6,
    Infinity60Led = 7,
    InfinityErgoDoxBacklight = 8,
    InfinityErgoDoxLcd = 9,
    InfinityErgoDoxLcdDual = 10,
    InfinityErgoDoxLcdBacklight = 11,
}

/// Complete list of Input Club and Hexgears backlit/LCD movie profiles.
pub const ALL_MOVIE_BOARDS: [MovieBoardId; 11] = [
    MovieBoardId::KeystoneFullsize,
    MovieBoardId::KeystoneTkl,
    MovieBoardId::Kira,
    MovieBoardId::HexgearsGemini,
    MovieBoardId::KType,
    MovieBoardId::WhiteFox,
    MovieBoardId::Infinity60Led,
    MovieBoardId::InfinityErgoDoxBacklight,
    MovieBoardId::InfinityErgoDoxLcd,
    MovieBoardId::InfinityErgoDoxLcdDual,
    MovieBoardId::InfinityErgoDoxLcdBacklight,
];

/// Optional per-frame RGB backlight color tag appended to `h0073 MoviePresent`.
///
/// Infinity ErgoDox ST7565R LCDs drive their RGB backlight via three 16-bit
/// `FTM0` PWM channels (48-bit RGB16), while 24-bit RGB8 colors expand cleanly
/// via `c * 257`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum BacklightColorFormat {
    /// Single 24-bit RGB color (`[r, g, b]`).
    Rgb8 = 1,
    /// Single 48-bit RGB color (`[r_lo, r_hi, g_lo, g_hi, b_lo, b_hi]`, native FTM0 PWM).
    Rgb16 = 2,
    /// Independent left + right 24-bit RGB colors (6 bytes) for dual-half LCDs.
    DualRgb8 = 3,
    /// Independent left + right 48-bit RGB colors (12 bytes) for dual-half LCDs.
    DualRgb16 = 4,
}

impl TryFrom<u8> for BacklightColorFormat {
    type Error = ();
    fn try_from(v: u8) -> Result<Self, ()> {
        match v {
            1 => Ok(Self::Rgb8),
            2 => Ok(Self::Rgb16),
            3 => Ok(Self::DualRgb8),
            4 => Ok(Self::DualRgb16),
            _ => Err(()),
        }
    }
}

/// Native 48-bit (3 x 16-bit) RGB backlight color matching Infinity ErgoDox `FTM0_C0V..C2V`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct LcdBacklightColor {
    pub r: u16,
    pub g: u16,
    pub b: u16,
}

impl LcdBacklightColor {
    pub const fn new(r: u16, g: u16, b: u16) -> Self {
        Self { r, g, b }
    }

    /// Expand 24-bit RGB8 into full-range 48-bit RGB16 (`0x00 -> 0x0000`, `0xFF -> 0xFFFF`).
    pub const fn from_rgb8(r: u8, g: u8, b: u8) -> Self {
        Self {
            r: (r as u16) * 257,
            g: (g as u16) * 257,
            b: (b as u16) * 257,
        }
    }

    pub const fn to_rgb8(self) -> [u8; 3] {
        [
            (self.r >> 8) as u8,
            (self.g >> 8) as u8,
            (self.b >> 8) as u8,
        ]
    }
}

/// Optional per-frame RGB backlight update carried in `h0073 MoviePresent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum MovieFrameBacklight {
    Rgb8([u8; 3]),
    Rgb16(LcdBacklightColor),
    DualRgb8([u8; 3], [u8; 3]),
    DualRgb16(LcdBacklightColor, LcdBacklightColor),
}

/// `h0073 MoviePresent` request with optional atomic per-frame RGB backlight color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoviePresentRequest {
    pub protocol_version: u8,
    pub session_id: u16,
    pub frame_id: u16,
    pub backlight: Option<MovieFrameBacklight>,
}

impl MoviePresentRequest {
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, StatusCode> {
        let needed = match self.backlight {
            None => 5,
            Some(MovieFrameBacklight::Rgb8(_)) => 9,
            Some(MovieFrameBacklight::Rgb16(_)) | Some(MovieFrameBacklight::DualRgb8(_, _)) => 12,
            Some(MovieFrameBacklight::DualRgb16(_, _)) => 18,
        };
        if out.len() < needed {
            return Err(StatusCode::OutOfRange);
        }
        out[0] = self.protocol_version;
        out[1..3].copy_from_slice(&self.session_id.to_le_bytes());
        out[3..5].copy_from_slice(&self.frame_id.to_le_bytes());
        match self.backlight {
            None => {}
            Some(MovieFrameBacklight::Rgb8(rgb)) => {
                out[5] = BacklightColorFormat::Rgb8 as u8;
                out[6..9].copy_from_slice(&rgb);
            }
            Some(MovieFrameBacklight::Rgb16(c)) => {
                out[5] = BacklightColorFormat::Rgb16 as u8;
                out[6..8].copy_from_slice(&c.r.to_le_bytes());
                out[8..10].copy_from_slice(&c.g.to_le_bytes());
                out[10..12].copy_from_slice(&c.b.to_le_bytes());
            }
            Some(MovieFrameBacklight::DualRgb8(l, r)) => {
                out[5] = BacklightColorFormat::DualRgb8 as u8;
                out[6..9].copy_from_slice(&l);
                out[9..12].copy_from_slice(&r);
            }
            Some(MovieFrameBacklight::DualRgb16(l, r)) => {
                out[5] = BacklightColorFormat::DualRgb16 as u8;
                out[6..8].copy_from_slice(&l.r.to_le_bytes());
                out[8..10].copy_from_slice(&l.g.to_le_bytes());
                out[10..12].copy_from_slice(&l.b.to_le_bytes());
                out[12..14].copy_from_slice(&r.r.to_le_bytes());
                out[14..16].copy_from_slice(&r.g.to_le_bytes());
                out[16..18].copy_from_slice(&r.b.to_le_bytes());
            }
        }
        Ok(needed)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, StatusCode> {
        if bytes.len() < 5 {
            return Err(StatusCode::InvalidParameter);
        }
        let protocol_version = bytes[0];
        let session_id = u16::from_le_bytes([bytes[1], bytes[2]]);
        let frame_id = u16::from_le_bytes([bytes[3], bytes[4]]);
        let backlight = if bytes.len() > 5 {
            let fmt = BacklightColorFormat::try_from(bytes[5])
                .map_err(|_| StatusCode::InvalidParameter)?;
            let data = &bytes[6..];
            match fmt {
                BacklightColorFormat::Rgb8 if data.len() >= 3 => {
                    Some(MovieFrameBacklight::Rgb8([data[0], data[1], data[2]]))
                }
                BacklightColorFormat::Rgb16 if data.len() >= 6 => {
                    Some(MovieFrameBacklight::Rgb16(LcdBacklightColor::new(
                        u16::from_le_bytes([data[0], data[1]]),
                        u16::from_le_bytes([data[2], data[3]]),
                        u16::from_le_bytes([data[4], data[5]]),
                    )))
                }
                BacklightColorFormat::DualRgb8 if data.len() >= 6 => {
                    Some(MovieFrameBacklight::DualRgb8(
                        [data[0], data[1], data[2]],
                        [data[3], data[4], data[5]],
                    ))
                }
                BacklightColorFormat::DualRgb16 if data.len() >= 12 => {
                    Some(MovieFrameBacklight::DualRgb16(
                        LcdBacklightColor::new(
                            u16::from_le_bytes([data[0], data[1]]),
                            u16::from_le_bytes([data[2], data[3]]),
                            u16::from_le_bytes([data[4], data[5]]),
                        ),
                        LcdBacklightColor::new(
                            u16::from_le_bytes([data[6], data[7]]),
                            u16::from_le_bytes([data[8], data[9]]),
                            u16::from_le_bytes([data[10], data[11]]),
                        ),
                    ))
                }
                _ => return Err(StatusCode::InvalidParameter),
            }
        } else {
            None
        };
        Ok(Self {
            protocol_version,
            session_id,
            frame_id,
            backlight,
        })
    }
}

/// `h0070` MovieCapabilities reply (16 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovieCapabilitiesReply {
    pub status: StatusCode,
    pub protocol_version: u8,
    pub topology_rev: u16,
    pub pixel_count: u16,
    pub format: u8,
    pub max_brightness: u8,
    pub max_chunk_bytes: u16,
    pub staging_depth: u8,
    pub max_fps: u8,
    pub grid_cols: u8,
    pub grid_rows: u8,
    /// Per-frame RGB backlight depth in bits (`0`, `24`, or `48` for Infinity ErgoDox FTM0 RGB16).
    pub backlight_color_bits: u8,
    pub reserved: u8,
}

impl MovieCapabilitiesReply {
    pub const WIRE_LEN: usize = 16;

    /// Construct the verified `h0070` movie capability descriptor for any Input Club
    /// or Hexgears backlit LED or LCD keyboard target.
    pub const fn for_board(board: MovieBoardId) -> Self {
        let (pixel_count, format, max_fps, grid_cols, grid_rows, backlight_color_bits) = match board
        {
            MovieBoardId::KeystoneFullsize => (115, MoviePixelFormat::Rgb8 as u8, 60, 22, 6, 0),
            MovieBoardId::KeystoneTkl => (94, MoviePixelFormat::Rgb8 as u8, 60, 18, 6, 0),
            MovieBoardId::Kira => (125, MoviePixelFormat::Rgb8 as u8, 45, 19, 6, 0),
            MovieBoardId::HexgearsGemini => (119, MoviePixelFormat::Rgb8 as u8, 45, 17, 6, 0),
            MovieBoardId::KType => (119, MoviePixelFormat::Rgb8 as u8, 30, 17, 6, 0),
            MovieBoardId::WhiteFox => (68, MoviePixelFormat::Mono8 as u8, 30, 16, 5, 0),
            MovieBoardId::Infinity60Led => (61, MoviePixelFormat::Mono8 as u8, 30, 15, 5, 0),
            MovieBoardId::InfinityErgoDoxBacklight => {
                (38, MoviePixelFormat::Mono8 as u8, 30, 9, 5, 0)
            }
            MovieBoardId::InfinityErgoDoxLcd => {
                (512, MoviePixelFormat::Mono1BitPage as u8, 30, 128, 32, 48)
            }
            MovieBoardId::InfinityErgoDoxLcdDual => {
                (1024, MoviePixelFormat::Mono1BitPage as u8, 20, 255, 32, 48)
            }
            MovieBoardId::InfinityErgoDoxLcdBacklight => {
                (1, MoviePixelFormat::ZoneRgb8 as u8, 30, 1, 1, 48)
            }
        };
        Self {
            status: StatusCode::Ok,
            protocol_version: KEYSTONE_PROTOCOL_VERSION,
            topology_rev: 1,
            pixel_count,
            format,
            max_brightness: 255,
            max_chunk_bytes: MAX_MOVIE_CHUNK_BYTES as u16,
            staging_depth: 2,
            max_fps,
            grid_cols,
            grid_rows,
            backlight_color_bits,
            reserved: 0,
        }
    }

    pub fn encode(&self) -> [u8; Self::WIRE_LEN] {
        let mut out = [0u8; Self::WIRE_LEN];
        out[0] = self.status as u8;
        out[1] = self.protocol_version;
        out[2..4].copy_from_slice(&self.topology_rev.to_le_bytes());
        out[4..6].copy_from_slice(&self.pixel_count.to_le_bytes());
        out[6] = self.format;
        out[7] = self.max_brightness;
        out[8..10].copy_from_slice(&self.max_chunk_bytes.to_le_bytes());
        out[10] = self.staging_depth;
        out[11] = self.max_fps;
        out[12] = self.grid_cols;
        out[13] = self.grid_rows;
        out[14] = self.backlight_color_bits;
        out[15] = self.reserved;
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, StatusCode> {
        if bytes.len() < Self::WIRE_LEN {
            return Err(StatusCode::InvalidParameter);
        }
        Ok(Self {
            status: StatusCode::try_from(bytes[0]).map_err(|_| StatusCode::InvalidParameter)?,
            protocol_version: bytes[1],
            topology_rev: u16::from_le_bytes([bytes[2], bytes[3]]),
            pixel_count: u16::from_le_bytes([bytes[4], bytes[5]]),
            format: bytes[6],
            max_brightness: bytes[7],
            max_chunk_bytes: u16::from_le_bytes([bytes[8], bytes[9]]),
            staging_depth: bytes[10],
            max_fps: bytes[11],
            grid_cols: bytes[12],
            grid_rows: bytes[13],
            backlight_color_bits: bytes[14],
            reserved: bytes[15],
        })
    }
}

/// Headless simulated Keystone HID-IO responder for CLI, GUI, and CI tests.
pub struct SimulatedKeystoneDevice {
    pub variant: BoardVariant,
    pub runtime: FirmwareRuntime,
    pub layout: PhysicalLayout,
    pub active_press: u16,
    pub active_release: u16,
    pub staged_press: u16,
    pub staged_release: u16,
    pub committed_generation: u32,
    pub audio_muted: bool,
    pub audio_volume: u8,
    pub audio_preset: u8,
    pub audio_stream_active: bool,
    pub audio_stream_rate_hz: u16,
    pub audio_stream_format: u8,
    pub audio_stream_gain: u8,
    pub audio_stream_bytes_rx: u32,
    pub adaptive_mode: u8,
    pub telemetry_epoch: u16,
    pub telemetry_seq: u16,
    pub subscribed_keys: Vec<u16, MAX_TELEMETRY_SUBSCRIBED_KEYS>,
    pub dfu_requested: bool,
}

impl SimulatedKeystoneDevice {
    pub fn new(variant: BoardVariant, runtime: FirmwareRuntime) -> Self {
        Self {
            variant,
            runtime,
            layout: PhysicalLayout::Ansi,
            active_press: 1200,
            active_release: 1000,
            staged_press: 1200,
            staged_release: 1000,
            committed_generation: 1,
            audio_muted: true,
            audio_volume: 64,
            audio_preset: 1,
            audio_stream_active: false,
            audio_stream_rate_hz: 11_025,
            audio_stream_format: AudioStreamFormat::PcmU8 as u8,
            audio_stream_gain: 180,
            audio_stream_bytes_rx: 0,
            adaptive_mode: 0,
            telemetry_epoch: 1,
            telemetry_seq: 0,
            subscribed_keys: Vec::new(),
            dfu_requested: false,
        }
    }

    pub fn capabilities(&self) -> CapabilitiesReply {
        let (max_scancode, dfu_pid) = match self.variant {
            BoardVariant::KeystoneFullsize => (115, 0x0026),
            BoardVariant::KeystoneTkl => (94, 0x0028),
        };
        let mut flags = cap_flags::MANUAL_ACTUATION
            | cap_flags::DEPTH_CROSSINGS
            | cap_flags::PEAK_INTENT
            | cap_flags::TELEMETRY_STREAM
            | cap_flags::ADAPTIVE_TYPING
            | cap_flags::RGB_MOVIES
            | cap_flags::AUDIO_SOUNDS
            | cap_flags::AUDIO_HOST_STREAM
            | cap_flags::SIGNED_DFU_HANDOFF;
        if self.runtime == FirmwareRuntime::Rmk {
            flags |= cap_flags::VIAL_DYNAMIC_KEYMAP;
        }
        CapabilitiesReply {
            status: StatusCode::Ok,
            protocol_version: KEYSTONE_PROTOCOL_VERSION,
            schema_version: SETTINGS_SCHEMA_VERSION,
            variant: self.variant as u8,
            layout: self.layout as u8,
            runtime: self.runtime as u8,
            switch_map_rev: 1,
            max_scancode,
            full_scale: 4000,
            min_hysteresis: 40,
            max_telemetry_keys: MAX_TELEMETRY_SUBSCRIBED_KEYS as u8,
            audio_preset_count: 4,
            feature_flags: flags,
            dfu_pid,
            reserved: 0,
        }
    }

    /// Handle a raw HID-IO command payload for `cmd_id` and write response bytes into `reply`.
    pub fn handle_command(&mut self, cmd_id: u16, payload: &[u8], reply: &mut [u8]) -> usize {
        match cmd_id {
            0x0060 => {
                if payload.is_empty() || payload[0] != KEYSTONE_PROTOCOL_VERSION {
                    reply[0] = StatusCode::UnsupportedVersion as u8;
                    reply[1] = KEYSTONE_PROTOCOL_VERSION;
                    return 2;
                }
                let enc = self.capabilities().encode();
                reply[..enc.len()].copy_from_slice(&enc);
                enc.len()
            }
            0x0062 => self.handle_settings(payload, reply),
            0x0063 => self.handle_telemetry_ctrl(payload, reply),
            0x0065 => self.handle_audio_ctrl(payload, reply),
            0x0070 => {
                let (pixels, cols) = match self.variant {
                    BoardVariant::KeystoneFullsize => (115, 22),
                    BoardVariant::KeystoneTkl => (94, 18),
                };
                let caps = MovieCapabilitiesReply {
                    status: StatusCode::Ok,
                    protocol_version: KEYSTONE_PROTOCOL_VERSION,
                    topology_rev: 1,
                    pixel_count: pixels,
                    format: MoviePixelFormat::Rgb8 as u8,
                    max_brightness: 255,
                    max_chunk_bytes: MAX_MOVIE_CHUNK_BYTES as u16,
                    staging_depth: 2,
                    max_fps: 30,
                    grid_cols: cols,
                    grid_rows: 6,
                    backlight_color_bits: 0,
                    reserved: 0,
                }
                .encode();
                reply[..caps.len()].copy_from_slice(&caps);
                caps.len()
            }
            0x0016 => {
                self.dfu_requested = true;
                reply[0] = 0;
                reply[1] = 0;
                2
            }
            _ => {
                reply[0] = StatusCode::NotSupported as u8;
                1
            }
        }
    }

    fn handle_settings(&mut self, payload: &[u8], reply: &mut [u8]) -> usize {
        if payload.len() < 2 {
            reply[0] = StatusCode::InvalidParameter as u8;
            return 1;
        }
        if payload[0] != KEYSTONE_PROTOCOL_VERSION {
            reply[0] = StatusCode::UnsupportedVersion as u8;
            return 1;
        }
        let Ok(op) = SettingsOp::try_from(payload[1]) else {
            reply[0] = StatusCode::InvalidParameter as u8;
            return 1;
        };
        match op {
            SettingsOp::ReadActive => {
                reply[0] = StatusCode::Ok as u8;
                reply[1..3].copy_from_slice(&self.active_press.to_le_bytes());
                reply[3..5].copy_from_slice(&self.active_release.to_le_bytes());
                reply[5] = self.audio_muted as u8;
                reply[6] = self.audio_volume;
                reply[7] = self.audio_preset;
                reply[8] = self.adaptive_mode;
                reply[9..13].copy_from_slice(&self.committed_generation.to_le_bytes());
                13
            }
            SettingsOp::StageDefaultThresholds => {
                if payload.len() < 6 {
                    reply[0] = StatusCode::InvalidParameter as u8;
                    return 1;
                }
                let press = u16::from_le_bytes([payload[2], payload[3]]);
                let release = u16::from_le_bytes([payload[4], payload[5]]);
                if press == 0 || press > 4000 || release >= press {
                    reply[0] = StatusCode::OutOfRange as u8;
                    return 1;
                }
                if press - release < 40 {
                    reply[0] = StatusCode::InsufficientHysteresis as u8;
                    return 1;
                }
                self.staged_press = press;
                self.staged_release = release;
                reply[0] = StatusCode::Ok as u8;
                1
            }
            SettingsOp::Validate => {
                reply[0] = StatusCode::Ok as u8;
                1
            }
            SettingsOp::Apply => {
                self.active_press = self.staged_press;
                self.active_release = self.staged_release;
                reply[0] = StatusCode::Ok as u8;
                1
            }
            SettingsOp::Commit => {
                self.active_press = self.staged_press;
                self.active_release = self.staged_release;
                self.committed_generation = self.committed_generation.wrapping_add(1);
                reply[0] = StatusCode::Ok as u8;
                reply[1..5].copy_from_slice(&self.committed_generation.to_le_bytes());
                5
            }
            SettingsOp::Cancel => {
                self.staged_press = self.active_press;
                self.staged_release = self.active_release;
                reply[0] = StatusCode::Ok as u8;
                1
            }
            SettingsOp::ResetScope => {
                self.active_press = 1200;
                self.active_release = 1000;
                self.staged_press = 1200;
                self.staged_release = 1000;
                self.audio_muted = true;
                self.adaptive_mode = 0;
                reply[0] = StatusCode::Ok as u8;
                1
            }
            _ => {
                reply[0] = StatusCode::Ok as u8;
                1
            }
        }
    }

    fn handle_telemetry_ctrl(&mut self, payload: &[u8], reply: &mut [u8]) -> usize {
        if payload.len() < 2 || payload[0] != KEYSTONE_PROTOCOL_VERSION {
            reply[0] = StatusCode::UnsupportedVersion as u8;
            return 1;
        }
        let count = payload[1] as usize;
        if count > MAX_TELEMETRY_SUBSCRIBED_KEYS || payload.len() < 2 + count * 2 {
            reply[0] = StatusCode::OutOfRange as u8;
            return 1;
        }
        self.subscribed_keys.clear();
        for i in 0..count {
            let sw = u16::from_le_bytes([payload[2 + i * 2], payload[3 + i * 2]]);
            let _ = self.subscribed_keys.push(sw);
        }
        self.telemetry_epoch = self.telemetry_epoch.wrapping_add(1);
        self.telemetry_seq = 0;
        reply[0] = StatusCode::Ok as u8;
        reply[1..3].copy_from_slice(&self.telemetry_epoch.to_le_bytes());
        3
    }

    fn handle_audio_ctrl(&mut self, payload: &[u8], reply: &mut [u8]) -> usize {
        if payload.len() < 2 || payload[0] != KEYSTONE_PROTOCOL_VERSION {
            reply[0] = StatusCode::UnsupportedVersion as u8;
            return 1;
        }
        let Ok(subcmd) = AudioSubcmd::try_from(payload[1]) else {
            reply[0] = StatusCode::InvalidParameter as u8;
            return 1;
        };
        match subcmd {
            AudioSubcmd::GetState => {
                reply[0] = StatusCode::Ok as u8;
                reply[1] = self.audio_muted as u8;
                reply[2] = self.audio_volume;
                reply[3] = self.audio_preset;
                4
            }
            AudioSubcmd::SetConfig if payload.len() >= 5 => {
                if payload[4] > 4 {
                    reply[0] = StatusCode::OutOfRange as u8;
                    return 1;
                }
                self.audio_muted = payload[2] != 0;
                self.audio_volume = payload[3];
                self.audio_preset = payload[4];
                reply[0] = StatusCode::Ok as u8;
                1
            }
            AudioSubcmd::Preview if payload.len() >= 3 => {
                if payload[2] > 4 {
                    reply[0] = StatusCode::OutOfRange as u8;
                    return 1;
                }
                reply[0] = StatusCode::Ok as u8;
                1
            }
            AudioSubcmd::StreamStart if payload.len() >= 6 => {
                let rate = u16::from_le_bytes([payload[2], payload[3]]);
                let Ok(fmt) = AudioStreamFormat::try_from(payload[4]) else {
                    reply[0] = StatusCode::InvalidParameter as u8;
                    return 1;
                };
                if !matches!(rate, 11_025 | 22_050 | 44_100) {
                    reply[0] = StatusCode::OutOfRange as u8;
                    return 1;
                }
                self.audio_stream_active = true;
                self.audio_stream_rate_hz = rate;
                self.audio_stream_format = fmt as u8;
                self.audio_stream_gain = payload[5];
                self.audio_stream_bytes_rx = 0;
                reply[0] = StatusCode::Ok as u8;
                1
            }
            AudioSubcmd::StreamChunk if payload.len() > 2 => {
                if !self.audio_stream_active {
                    reply[0] = StatusCode::InvalidSession as u8;
                    return 1;
                }
                let data = &payload[2..];
                if data.len() > MAX_AUDIO_STREAM_CHUNK_BYTES {
                    reply[0] = StatusCode::OutOfRange as u8;
                    return 1;
                }
                self.audio_stream_bytes_rx =
                    self.audio_stream_bytes_rx.saturating_add(data.len() as u32);
                let accepted = data.len() as u16;
                reply[0] = StatusCode::Ok as u8;
                reply[1..3].copy_from_slice(&accepted.to_le_bytes());
                reply[3..5].copy_from_slice(&2048u16.to_le_bytes());
                5
            }
            AudioSubcmd::StreamStop => {
                self.audio_stream_active = false;
                reply[0] = StatusCode::Ok as u8;
                1
            }
            AudioSubcmd::StreamStatus => {
                reply[0] = StatusCode::Ok as u8;
                reply[1] = self.audio_stream_active as u8;
                reply[2..4].copy_from_slice(&self.audio_stream_rate_hz.to_le_bytes());
                reply[4] = self.audio_stream_format;
                reply[5] = self.audio_stream_gain;
                reply[6..8].copy_from_slice(&0u16.to_le_bytes());
                reply[8..10].copy_from_slice(&2048u16.to_le_bytes());
                10
            }
            _ => {
                reply[0] = StatusCode::InvalidParameter as u8;
                1
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_golden_vector_roundtrip() {
        let mut dev =
            SimulatedKeystoneDevice::new(BoardVariant::KeystoneFullsize, FirmwareRuntime::Rmk);
        let mut reply = [0u8; 64];
        let n = dev.handle_command(0x0060, &[KEYSTONE_PROTOCOL_VERSION], &mut reply);
        assert_eq!(n, CapabilitiesReply::WIRE_LEN);
        // Golden wire bytes for Fullsize RMK v1 ANSI
        let expected_prefix: [u8; 16] = [
            0x00, 0x01, 0x01, 0x01, 0x00, 0x02, // status, proto, schema, FS, ANSI, RMK
            0x01, 0x00, // switch_map_rev = 1
            0x73, 0x00, // max_scancode = 115
            0xa0, 0x0f, // full_scale = 4000
            0x28, 0x00, // min_hysteresis = 40
            0x0c, 0x04, // max_telemetry_keys = 12, audio_presets = 4
        ];
        assert_eq!(&reply[..16], &expected_prefix);
        let decoded = CapabilitiesReply::decode(&reply[..n]).unwrap();
        assert_eq!(decoded.dfu_pid, 0x0026);
        assert_ne!(decoded.feature_flags & cap_flags::VIAL_DYNAMIC_KEYMAP, 0);

        // Unknown protocol version returns explicit UnsupportedVersion
        let n_bad = dev.handle_command(0x0060, &[99], &mut reply);
        assert_eq!(n_bad, 2);
        assert_eq!(reply[0], StatusCode::UnsupportedVersion as u8);
    }

    #[test]
    fn settings_transaction_stage_validate_apply_commit_cancel_and_rejects() {
        let mut dev =
            SimulatedKeystoneDevice::new(BoardVariant::KeystoneTkl, FirmwareRuntime::Rtic);
        let mut reply = [0u8; 64];

        // Reject insufficient hysteresis (press=1000, release=980 < 40 gap)
        let n = dev.handle_command(
            0x0062,
            &[
                1,
                SettingsOp::StageDefaultThresholds as u8,
                0xe8,
                0x03,
                0xd4,
                0x03,
            ],
            &mut reply,
        );
        assert_eq!((n, reply[0]), (1, StatusCode::InsufficientHysteresis as u8));

        // Stage valid (press=1600, release=1400), cancel restores 1200/1000
        assert_eq!(
            dev.handle_command(
                0x0062,
                &[
                    1,
                    SettingsOp::StageDefaultThresholds as u8,
                    0x40,
                    0x06,
                    0x78,
                    0x05
                ],
                &mut reply,
            ),
            1
        );
        assert_eq!(reply[0], StatusCode::Ok as u8);
        dev.handle_command(0x0062, &[1, SettingsOp::Cancel as u8], &mut reply);
        assert_eq!((dev.staged_press, dev.staged_release), (1200, 1000));

        // Stage, apply, commit increments generation
        dev.handle_command(
            0x0062,
            &[
                1,
                SettingsOp::StageDefaultThresholds as u8,
                0x40,
                0x06,
                0x78,
                0x05,
            ],
            &mut reply,
        );
        dev.handle_command(0x0062, &[1, SettingsOp::Apply as u8], &mut reply);
        let cn = dev.handle_command(0x0062, &[1, SettingsOp::Commit as u8], &mut reply);
        assert_eq!(cn, 5);
        assert_eq!(reply[0], StatusCode::Ok as u8);
        assert_eq!(u32::from_le_bytes(reply[1..5].try_into().unwrap()), 2);
        assert_eq!((dev.active_press, dev.active_release), (1600, 1400));
    }

    #[test]
    fn telemetry_frame_fits_usb_64_byte_budget_and_roundtrips() {
        let mut samples = Vec::new();
        for sw in 1u16..=12 {
            samples.push((sw, sw * 250)).unwrap();
        }
        let frame = TelemetryFrame {
            epoch: 3,
            sequence: 42,
            device_time_ms: 123_456,
            flags: TelemetryFrame::FLAG_FULL_SNAPSHOT,
            reserved: 0,
            dropped_frames: 1,
            samples,
        };
        let mut buf = [0u8; 64];
        let used = frame.encode(&mut buf).unwrap();
        assert_eq!(used, 60); // 12 + 12*4 = 60 <= 64 byte HID-IO report!
        let decoded = TelemetryFrame::decode(&buf[..used]).unwrap();
        assert_eq!(decoded, frame);
    }

    #[test]
    fn audio_and_movie_capabilities_roundtrip() {
        let mut dev =
            SimulatedKeystoneDevice::new(BoardVariant::KeystoneFullsize, FirmwareRuntime::Rtic);
        let mut reply = [0u8; 64];
        let n = dev.handle_command(0x0065, &[1, 0x01], &mut reply);
        assert_eq!(&reply[..n], &[0, 1, 64, 1]); // muted by default

        let mn = dev.handle_command(0x0070, &[1], &mut reply);
        let mc = MovieCapabilitiesReply::decode(&reply[..mn]).unwrap();
        assert_eq!(
            (mc.pixel_count, mc.grid_cols, mc.grid_rows, mc.max_fps),
            (115, 22, 6, 30)
        );
    }

    #[test]
    fn all_input_club_and_hexgears_movie_board_profiles_roundtrip() {
        for board in ALL_MOVIE_BOARDS {
            let caps = MovieCapabilitiesReply::for_board(board);
            let enc = caps.encode();
            let dec = MovieCapabilitiesReply::decode(&enc).unwrap();
            assert_eq!(dec, caps);
            assert!(dec.pixel_count > 0);
            assert!(dec.max_fps > 0);
        }
        assert_eq!(
            MovieCapabilitiesReply::for_board(MovieBoardId::Kira).pixel_count,
            125
        );
        assert_eq!(
            MovieCapabilitiesReply::for_board(MovieBoardId::HexgearsGemini).pixel_count,
            119
        );
        assert_eq!(
            MovieCapabilitiesReply::for_board(MovieBoardId::KType).pixel_count,
            119
        );
        assert_eq!(
            MovieCapabilitiesReply::for_board(MovieBoardId::WhiteFox).pixel_count,
            68
        );
        assert_eq!(
            MovieCapabilitiesReply::for_board(MovieBoardId::Infinity60Led).pixel_count,
            61
        );
        let lcd = MovieCapabilitiesReply::for_board(MovieBoardId::InfinityErgoDoxLcd);
        assert_eq!(lcd.format, MoviePixelFormat::Mono1BitPage as u8);
        assert_eq!(lcd.pixel_count, 512);
    }

    #[test]
    fn host_audio_stream_start_chunk_status_stop_roundtrip() {
        let mut dev =
            SimulatedKeystoneDevice::new(BoardVariant::KeystoneFullsize, FirmwareRuntime::Rmk);
        let mut reply = [0u8; 64];

        // Chunk before start fails with InvalidSession
        assert_eq!(
            dev.handle_command(
                0x0065,
                &[
                    KEYSTONE_PROTOCOL_VERSION,
                    AudioSubcmd::StreamChunk as u8,
                    128,
                    200
                ],
                &mut reply,
            ),
            1
        );
        assert_eq!(reply[0], StatusCode::InvalidSession as u8);

        // Start 11.025 kHz PcmU8 stream
        let rate = 11_025u16.to_le_bytes();
        let start = [
            KEYSTONE_PROTOCOL_VERSION,
            AudioSubcmd::StreamStart as u8,
            rate[0],
            rate[1],
            AudioStreamFormat::PcmU8 as u8,
            200,
        ];
        assert_eq!(dev.handle_command(0x0065, &start, &mut reply), 1);
        assert_eq!(reply[0], StatusCode::Ok as u8);

        // Push 32 bytes of PCM audio
        let mut chunk = [0u8; 34];
        chunk[0] = KEYSTONE_PROTOCOL_VERSION;
        chunk[1] = AudioSubcmd::StreamChunk as u8;
        chunk[2..].fill(160);
        assert_eq!(dev.handle_command(0x0065, &chunk, &mut reply), 5);
        assert_eq!(reply[0], StatusCode::Ok as u8);
        assert_eq!(u16::from_le_bytes([reply[1], reply[2]]), 32);

        // Query status & stop
        assert_eq!(
            dev.handle_command(
                0x0065,
                &[KEYSTONE_PROTOCOL_VERSION, AudioSubcmd::StreamStatus as u8],
                &mut reply,
            ),
            10
        );
        assert_eq!(reply[0], StatusCode::Ok as u8);
        assert_eq!(reply[1], 1);
        assert_eq!(
            dev.handle_command(
                0x0065,
                &[KEYSTONE_PROTOCOL_VERSION, AudioSubcmd::StreamStop as u8],
                &mut reply,
            ),
            1
        );
        assert_eq!(reply[0], StatusCode::Ok as u8);
        assert!(!dev.audio_stream_active);
    }

    #[test]
    fn movie_present_per_frame_rgb_backlight_roundtrips() {
        assert_eq!(
            MovieCapabilitiesReply::for_board(MovieBoardId::InfinityErgoDoxLcd)
                .backlight_color_bits,
            48
        );
        assert_eq!(
            MovieCapabilitiesReply::for_board(MovieBoardId::InfinityErgoDoxLcdDual)
                .backlight_color_bits,
            48
        );
        assert_eq!(
            MovieCapabilitiesReply::for_board(MovieBoardId::KeystoneFullsize).backlight_color_bits,
            0
        );

        let cases = [
            None,
            Some(MovieFrameBacklight::Rgb8([0x10, 0x80, 0xFF])),
            Some(MovieFrameBacklight::Rgb16(LcdBacklightColor::new(
                0x0FFF, 0x1444, 0x0032,
            ))),
            Some(MovieFrameBacklight::DualRgb8([255, 0, 0], [0, 255, 0])),
            Some(MovieFrameBacklight::DualRgb16(
                LcdBacklightColor::from_rgb8(255, 64, 0),
                LcdBacklightColor::from_rgb8(0, 128, 255),
            )),
        ];
        for bl in cases {
            let req = MoviePresentRequest {
                protocol_version: KEYSTONE_PROTOCOL_VERSION,
                session_id: 7,
                frame_id: 42,
                backlight: bl,
            };
            let mut buf = [0u8; 32];
            let n = req.encode(&mut buf).unwrap();
            let dec = MoviePresentRequest::decode(&buf[..n]).unwrap();
            assert_eq!(dec, req);
        }
        assert_eq!(
            LcdBacklightColor::from_rgb8(0x12, 0x80, 0xFF).to_rgb8(),
            [0x12, 0x80, 0xFF]
        );
        assert!(MoviePresentRequest::decode(&[1, 1, 0, 1, 0, 99]).is_err());
    }
}
