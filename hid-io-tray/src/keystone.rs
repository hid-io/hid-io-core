// Copyright 2026 Input Club / Kiibohd Contributors
//
// Licensed under the Apache License, Version 2.0, <LICENSE-APACHE or
// http://apache.org/licenses/LICENSE-2.0> or the MIT license <LICENSE-MIT or
// http://opensource.org/licenses/MIT>, at your option. This file may not be
// copied, modified, or distributed except according to those terms.

//! Keystone host client, staged/applied/saved settings transactions, profile manager,
//! signed DFU board-match verifier, virtual analog gamepad mapper, and creative-app adapter.

use std::collections::BTreeMap;
use std::error::Error;

pub const PROTOCOL_VERSION: u8 = 1;
pub const FULL_TRAVEL: u16 = 4000;
pub const MIN_HYSTERESIS: u16 = 40;

pub const CMD_CAPABILITIES: u16 = 0x0060;
pub const CMD_HEALTH: u16 = 0x0061;
pub const CMD_SETTINGS: u16 = 0x0062;
pub const CMD_TELEMETRY_CTRL: u16 = 0x0063;
pub const CMD_TELEMETRY_FRAME: u16 = 0x0064;
pub const CMD_AUDIO: u16 = 0x0065;
pub const CMD_MOVIE_CAPS: u16 = 0x0070;
pub const CMD_FLASH_MODE: u16 = 0x0016;

pub const TARGET_KEYSTONE_FS: u32 = u32::from_be_bytes(*b"KSFS");
pub const TARGET_KEYSTONE_TKL: u32 = u32::from_be_bytes(*b"KSTK");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardVariant {
    Fullsize = 1,
    Tkl = 2,
}

impl BoardVariant {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Fullsize),
            2 => Some(Self::Tkl),
            _ => None,
        }
    }

    pub fn expected_dfu_target(self) -> u32 {
        match self {
            Self::Fullsize => TARGET_KEYSTONE_FS,
            Self::Tkl => TARGET_KEYSTONE_TKL,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fullsize => "Keystone Fullsize",
            Self::Tkl => "Keystone TKL",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capabilities {
    pub protocol_version: u8,
    pub schema_version: u8,
    pub variant: BoardVariant,
    pub layout: u8,
    pub runtime: u8,
    pub switch_map_rev: u16,
    pub max_scancode: u16,
    pub full_travel: u16,
    pub min_hysteresis: u16,
    pub max_subscribed_keys: u8,
    pub audio_presets: u8,
    pub feature_flags: u32,
    pub dfu_pid: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveSettings {
    pub default_press: u16,
    pub default_release: u16,
    pub audio_muted: bool,
    pub audio_volume: u8,
    pub audio_preset: u8,
    pub adaptive_mode: u8,
    pub generation: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HealthSummary {
    pub unhealthy_keys: u16,
    pub mcu_temp_current: u16,
    pub mcu_temp_min: u16,
    pub mcu_temp_max: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelemetryFrame {
    pub epoch: u16,
    pub seq: u16,
    pub device_time_ms: u32,
    pub flags: u8,
    pub drops: u16,
    pub keys: Vec<(u16, u16)>,
}

/// Persistence state surfaced clearly in CLI and GUI ("Staged vs Applied vs Saved").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PersistenceState {
    Saved,
    AppliedVolatile,
    StagedUnapplied,
}

/// Abstract HID-IO single-report command transport (implemented over live hidapi or simulator).
pub trait KeystoneTransport {
    fn command(&mut self, id: u16, payload: &[u8]) -> Result<Vec<u8>, Box<dyn Error>>;
    fn read_telemetry(&mut self, timeout_ms: i32)
    -> Result<Option<TelemetryFrame>, Box<dyn Error>>;
}

/// Live `hidapi::HidDevice` transport for Keystone HID-IO (`usage_page=0xFF1C`, `usage=0x1100`).
pub struct HidApiTransport {
    device: hidapi::HidDevice,
    timeout_ms: i32,
}

impl HidApiTransport {
    pub fn open_first() -> Result<(String, Self), Box<dyn Error>> {
        let api = hidapi::HidApi::new()?;
        let info = api
            .device_list()
            .find(|d| d.usage_page() == crate::USAGE_PAGE && d.usage() == crate::USAGE)
            .ok_or("No HID-IO keyboard found (usage_page=0xFF1C, usage=0x1100)")?;
        let name = info
            .product_string()
            .unwrap_or("Keystone HID-IO")
            .to_owned();
        let device = info.open_device(&api)?;
        Ok((
            name,
            Self {
                device,
                timeout_ms: 500,
            },
        ))
    }
}

impl KeystoneTransport for HidApiTransport {
    fn command(&mut self, id: u16, payload: &[u8]) -> Result<Vec<u8>, Box<dyn Error>> {
        let req = crate::request(id, payload)?;
        if self.device.write(&req)? != req.len() {
            return Err("Short HID-IO write".into());
        }
        let mut buf = [0u8; 64];
        for _ in 0..8 {
            let n = self.device.read_timeout(&mut buf, self.timeout_ms)?;
            if n == 0 {
                return Err(format!("HID-IO timeout waiting for {id:#06x}").into());
            }
            let rid = u16::from_le_bytes([buf[2], buf[3]]);
            if rid == id {
                return Ok(crate::payload(&buf[..n], 1, id)?.to_vec());
            }
        }
        Err(format!("Did not receive ACK for {id:#06x}").into())
    }

    fn read_telemetry(
        &mut self,
        timeout_ms: i32,
    ) -> Result<Option<TelemetryFrame>, Box<dyn Error>> {
        let mut buf = [0u8; 64];
        let n = self.device.read_timeout(&mut buf, timeout_ms)?;
        if n < 16 {
            return Ok(None);
        }
        let rid = u16::from_le_bytes([buf[2], buf[3]]);
        if rid != CMD_TELEMETRY_FRAME {
            return Ok(None);
        }
        let plen = usize::from(buf[1]).saturating_sub(2);
        let data = buf.get(4..4 + plen).ok_or("Truncated telemetry frame")?;
        Ok(parse_telemetry_frame(data))
    }
}

/// Deterministic headless Keystone simulator for CI, offline CLI, and GUI previews.
pub struct SimulatedTransport {
    pub variant: BoardVariant,
    pub layout: u8,
    pub runtime: u8,
    pub active: ActiveSettings,
    pub staged: ActiveSettings,
    pub overrides: BTreeMap<u16, (u16, u16)>,
    pub subscribed: Vec<u16>,
    pub telemetry_epoch: u16,
    pub telemetry_seq: u16,
    pub travel: BTreeMap<u16, u16>,
    pub dfu_entered: bool,
    pub recalibrations: u32,
    pub audio_previews: Vec<u8>,
}

impl SimulatedTransport {
    pub fn new(variant: BoardVariant) -> Self {
        let def = ActiveSettings {
            default_press: 1200,
            default_release: 1000,
            audio_muted: true,
            audio_volume: 64,
            audio_preset: 1,
            adaptive_mode: 0,
            generation: 0,
        };
        Self {
            variant,
            layout: 0,
            runtime: 2,
            staged: def.clone(),
            active: def,
            overrides: BTreeMap::new(),
            subscribed: Vec::new(),
            telemetry_epoch: 1,
            telemetry_seq: 0,
            travel: BTreeMap::new(),
            dfu_entered: false,
            recalibrations: 0,
            audio_previews: Vec::new(),
        }
    }
}

impl KeystoneTransport for SimulatedTransport {
    fn command(&mut self, id: u16, payload: &[u8]) -> Result<Vec<u8>, Box<dyn Error>> {
        match id {
            CMD_CAPABILITIES => {
                if payload.first().copied() != Some(PROTOCOL_VERSION) {
                    return Ok(vec![0x01, PROTOCOL_VERSION]);
                }
                let max_sw: u16 = match self.variant {
                    BoardVariant::Fullsize => 115,
                    BoardVariant::Tkl => 94,
                };
                let dfu_pid: u16 = match self.variant {
                    BoardVariant::Fullsize => 0x0026,
                    BoardVariant::Tkl => 0x0028,
                };
                let mut out = vec![0u8; 24];
                out[0] = 0x00;
                out[1] = PROTOCOL_VERSION;
                out[2] = 1;
                out[3] = self.variant as u8;
                out[4] = self.layout;
                out[5] = self.runtime;
                out[6..8].copy_from_slice(&1u16.to_le_bytes());
                out[8..10].copy_from_slice(&max_sw.to_le_bytes());
                out[10..12].copy_from_slice(&FULL_TRAVEL.to_le_bytes());
                out[12..14].copy_from_slice(&MIN_HYSTERESIS.to_le_bytes());
                out[14] = 12;
                out[15] = 4;
                out[16..20].copy_from_slice(&0x01FFu32.to_le_bytes());
                out[20..22].copy_from_slice(&dfu_pid.to_le_bytes());
                Ok(out)
            }
            CMD_HEALTH => match payload.get(1).copied() {
                Some(0x01) => {
                    let mut out = vec![0u8; 9];
                    out[3..5].copy_from_slice(&310u16.to_le_bytes());
                    out[5..7].copy_from_slice(&300u16.to_le_bytes());
                    out[7..9].copy_from_slice(&325u16.to_le_bytes());
                    Ok(out)
                }
                Some(0x02) | Some(0x03) => {
                    self.recalibrations += 1;
                    Ok(vec![0x00])
                }
                _ => Ok(vec![0x02]),
            },
            CMD_SETTINGS => match payload.get(1).copied() {
                Some(0x01) => {
                    let mut out = vec![0u8; 13];
                    out[1..3].copy_from_slice(&self.active.default_press.to_le_bytes());
                    out[3..5].copy_from_slice(&self.active.default_release.to_le_bytes());
                    out[5] = self.active.audio_muted as u8;
                    out[6] = self.active.audio_volume;
                    out[7] = self.active.audio_preset;
                    out[8] = self.active.adaptive_mode;
                    out[9..13].copy_from_slice(&self.active.generation.to_le_bytes());
                    Ok(out)
                }
                Some(0x02) if payload.len() >= 6 => {
                    let p = u16::from_le_bytes([payload[2], payload[3]]);
                    let r = u16::from_le_bytes([payload[4], payload[5]]);
                    if p == 0 || p > FULL_TRAVEL || r >= p {
                        return Ok(vec![0x03]);
                    }
                    if p - r < MIN_HYSTERESIS {
                        return Ok(vec![0x04]);
                    }
                    self.staged.default_press = p;
                    self.staged.default_release = r;
                    Ok(vec![0x00])
                }
                Some(0x03) if payload.len() >= 8 => {
                    let sw = u16::from_le_bytes([payload[2], payload[3]]);
                    let p = u16::from_le_bytes([payload[4], payload[5]]);
                    let r = u16::from_le_bytes([payload[6], payload[7]]);
                    if sw == 0 || p == 0 || p > FULL_TRAVEL || r >= p {
                        return Ok(vec![0x03]);
                    }
                    if p - r < MIN_HYSTERESIS {
                        return Ok(vec![0x04]);
                    }
                    self.overrides.insert(sw, (p, r));
                    Ok(vec![0x00])
                }
                Some(0x04) if payload.len() >= 4 => {
                    let sw = u16::from_le_bytes([payload[2], payload[3]]);
                    self.overrides.remove(&sw);
                    Ok(vec![0x00])
                }
                Some(0x05) if payload.len() >= 6 => {
                    if payload[4] > 4 {
                        return Ok(vec![0x03]);
                    }
                    self.staged.audio_muted = payload[2] != 0;
                    self.staged.audio_volume = payload[3];
                    self.staged.audio_preset = payload[4];
                    Ok(vec![0x00])
                }
                Some(0x06) if payload.len() >= 3 => {
                    if payload[2] > 2 {
                        return Ok(vec![0x03]);
                    }
                    self.staged.adaptive_mode = payload[2];
                    Ok(vec![0x00])
                }
                Some(0x10) => Ok(vec![0x00]),
                Some(0x11) => {
                    let generation = self.active.generation;
                    self.active = self.staged.clone();
                    self.active.generation = generation;
                    Ok(vec![0x00])
                }
                Some(0x12) => {
                    self.active = self.staged.clone();
                    self.active.generation += 1;
                    self.staged.generation = self.active.generation;
                    let mut out = vec![0x00; 5];
                    out[1..5].copy_from_slice(&self.active.generation.to_le_bytes());
                    Ok(out)
                }
                Some(0x13) => {
                    self.staged = self.active.clone();
                    Ok(vec![0x00])
                }
                Some(0x14) if payload.len() >= 3 => {
                    if matches!(payload[2], 1 | 4) {
                        self.staged.default_press = 1200;
                        self.staged.default_release = 1000;
                        self.staged.audio_muted = true;
                        self.active = self.staged.clone();
                        self.overrides.clear();
                    }
                    Ok(vec![0x00])
                }
                _ => Ok(vec![0x02]),
            },
            CMD_TELEMETRY_CTRL => {
                let count = payload.get(1).copied().unwrap_or(0) as usize;
                self.subscribed.clear();
                for i in 0..count {
                    let sw = u16::from_le_bytes([payload[2 + i * 2], payload[3 + i * 2]]);
                    self.subscribed.push(sw);
                }
                self.telemetry_epoch = self.telemetry_epoch.wrapping_add(1);
                self.telemetry_seq = 0;
                let mut out = vec![0x00; 3];
                out[1..3].copy_from_slice(&self.telemetry_epoch.to_le_bytes());
                Ok(out)
            }
            CMD_AUDIO => match payload.get(1).copied() {
                Some(0x01) => Ok(vec![
                    0x00,
                    self.active.audio_muted as u8,
                    self.active.audio_volume,
                    self.active.audio_preset,
                ]),
                Some(0x02) if payload.len() >= 5 => {
                    self.active.audio_muted = payload[2] != 0;
                    self.active.audio_volume = payload[3];
                    self.active.audio_preset = payload[4];
                    self.staged.audio_muted = self.active.audio_muted;
                    self.staged.audio_volume = self.active.audio_volume;
                    self.staged.audio_preset = self.active.audio_preset;
                    Ok(vec![0x00])
                }
                Some(0x03) if payload.len() >= 3 => {
                    self.audio_previews.push(payload[2]);
                    Ok(vec![0x00])
                }
                _ => Ok(vec![0x02]),
            },
            CMD_FLASH_MODE => {
                self.dfu_entered = true;
                Ok(vec![0x00, 0x00])
            }
            _ => Ok(vec![0x05]),
        }
    }

    fn read_telemetry(
        &mut self,
        _timeout_ms: i32,
    ) -> Result<Option<TelemetryFrame>, Box<dyn Error>> {
        if self.subscribed.is_empty() {
            return Ok(None);
        }
        let seq = self.telemetry_seq;
        self.telemetry_seq = self.telemetry_seq.wrapping_add(1);
        let keys = self
            .subscribed
            .iter()
            .map(|&sw| (sw, self.travel.get(&sw).copied().unwrap_or(0)))
            .collect();
        Ok(Some(TelemetryFrame {
            epoch: self.telemetry_epoch,
            seq,
            device_time_ms: u32::from(seq) * 10,
            flags: if seq == 0 { 1 } else { 2 },
            drops: 0,
            keys,
        }))
    }
}

pub fn parse_telemetry_frame(data: &[u8]) -> Option<TelemetryFrame> {
    if data.len() < 12 {
        return None;
    }
    let epoch = u16::from_le_bytes([data[0], data[1]]);
    let seq = u16::from_le_bytes([data[2], data[3]]);
    let device_time_ms = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    let flags = data[8];
    let count = usize::from(data[9]);
    let drops = u16::from_le_bytes([data[10], data[11]]);
    if data.len() < 12 + count * 4 {
        return None;
    }
    let mut keys = Vec::with_capacity(count);
    for i in 0..count {
        let off = 12 + i * 4;
        let sw = u16::from_le_bytes([data[off], data[off + 1]]);
        let travel = u16::from_le_bytes([data[off + 2], data[off + 3]]);
        keys.push((sw, travel));
    }
    Some(TelemetryFrame {
        epoch,
        seq,
        device_time_ms,
        flags,
        drops,
        keys,
    })
}

/// High-level Keystone host client tracking Staged vs Applied vs Saved status.
pub struct KeystoneClient<T: KeystoneTransport> {
    pub transport: T,
    pub persistence: PersistenceState,
}

impl<T: KeystoneTransport> KeystoneClient<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            persistence: PersistenceState::Saved,
        }
    }

    fn check_status(rep: &[u8], op: &str) -> Result<(), Box<dyn Error>> {
        match rep.first().copied() {
            Some(0x00) => Ok(()),
            Some(code) => Err(format!("{op} failed with status {code:#04x}").into()),
            None => Err(format!("{op} returned empty reply").into()),
        }
    }

    pub fn capabilities(&mut self) -> Result<Capabilities, Box<dyn Error>> {
        let r = self
            .transport
            .command(CMD_CAPABILITIES, &[PROTOCOL_VERSION])?;
        Self::check_status(&r, "AnalogCapabilities")?;
        if r.len() < 24 {
            return Err("Truncated capabilities response".into());
        }
        let variant = BoardVariant::from_u8(r[3]).ok_or("Unknown Keystone board variant")?;
        Ok(Capabilities {
            protocol_version: r[1],
            schema_version: r[2],
            variant,
            layout: r[4],
            runtime: r[5],
            switch_map_rev: u16::from_le_bytes([r[6], r[7]]),
            max_scancode: u16::from_le_bytes([r[8], r[9]]),
            full_travel: u16::from_le_bytes([r[10], r[11]]),
            min_hysteresis: u16::from_le_bytes([r[12], r[13]]),
            max_subscribed_keys: r[14],
            audio_presets: r[15],
            feature_flags: u32::from_le_bytes([r[16], r[17], r[18], r[19]]),
            dfu_pid: u16::from_le_bytes([r[20], r[21]]),
        })
    }

    pub fn health(&mut self) -> Result<HealthSummary, Box<dyn Error>> {
        let r = self
            .transport
            .command(CMD_HEALTH, &[PROTOCOL_VERSION, 0x01])?;
        Self::check_status(&r, "AnalogHealth")?;
        if r.len() < 9 {
            return Err("Truncated health response".into());
        }
        Ok(HealthSummary {
            unhealthy_keys: u16::from_le_bytes([r[1], r[2]]),
            mcu_temp_current: u16::from_le_bytes([r[3], r[4]]),
            mcu_temp_min: u16::from_le_bytes([r[5], r[6]]),
            mcu_temp_max: u16::from_le_bytes([r[7], r[8]]),
        })
    }

    pub fn recalibrate(&mut self, scancode: Option<u16>) -> Result<(), Box<dyn Error>> {
        let req = match scancode {
            None => vec![PROTOCOL_VERSION, 0x02],
            Some(sw) => {
                let [lo, hi] = sw.to_le_bytes();
                vec![PROTOCOL_VERSION, 0x03, lo, hi]
            }
        };
        let r = self.transport.command(CMD_HEALTH, &req)?;
        Self::check_status(&r, "Recalibrate")
    }

    pub fn read_settings(&mut self) -> Result<ActiveSettings, Box<dyn Error>> {
        let r = self
            .transport
            .command(CMD_SETTINGS, &[PROTOCOL_VERSION, 0x01])?;
        Self::check_status(&r, "ReadActiveSettings")?;
        if r.len() < 13 {
            return Err("Truncated settings response".into());
        }
        Ok(ActiveSettings {
            default_press: u16::from_le_bytes([r[1], r[2]]),
            default_release: u16::from_le_bytes([r[3], r[4]]),
            audio_muted: r[5] != 0,
            audio_volume: r[6],
            audio_preset: r[7],
            adaptive_mode: r[8],
            generation: u32::from_le_bytes([r[9], r[10], r[11], r[12]]),
        })
    }

    pub fn stage_default_thresholds(
        &mut self,
        press: u16,
        release: u16,
    ) -> Result<(), Box<dyn Error>> {
        let mut req = [0u8; 6];
        req[0] = PROTOCOL_VERSION;
        req[1] = 0x02;
        req[2..4].copy_from_slice(&press.to_le_bytes());
        req[4..6].copy_from_slice(&release.to_le_bytes());
        let r = self.transport.command(CMD_SETTINGS, &req)?;
        Self::check_status(&r, "StageDefaultThresholds")?;
        self.persistence = PersistenceState::StagedUnapplied;
        Ok(())
    }

    pub fn stage_key_override(
        &mut self,
        scancode: u16,
        press: u16,
        release: u16,
    ) -> Result<(), Box<dyn Error>> {
        let mut req = [0u8; 8];
        req[0] = PROTOCOL_VERSION;
        req[1] = 0x03;
        req[2..4].copy_from_slice(&scancode.to_le_bytes());
        req[4..6].copy_from_slice(&press.to_le_bytes());
        req[6..8].copy_from_slice(&release.to_le_bytes());
        let r = self.transport.command(CMD_SETTINGS, &req)?;
        Self::check_status(&r, "StageKeyOverride")?;
        self.persistence = PersistenceState::StagedUnapplied;
        Ok(())
    }

    pub fn apply(&mut self) -> Result<(), Box<dyn Error>> {
        let r = self
            .transport
            .command(CMD_SETTINGS, &[PROTOCOL_VERSION, 0x11])?;
        Self::check_status(&r, "ApplySettings")?;
        self.persistence = PersistenceState::AppliedVolatile;
        Ok(())
    }

    pub fn commit(&mut self) -> Result<u32, Box<dyn Error>> {
        let r = self
            .transport
            .command(CMD_SETTINGS, &[PROTOCOL_VERSION, 0x12])?;
        Self::check_status(&r, "CommitSettings")?;
        if r.len() < 5 {
            return Err("Truncated commit reply".into());
        }
        self.persistence = PersistenceState::Saved;
        Ok(u32::from_le_bytes([r[1], r[2], r[3], r[4]]))
    }

    pub fn cancel(&mut self) -> Result<(), Box<dyn Error>> {
        let r = self
            .transport
            .command(CMD_SETTINGS, &[PROTOCOL_VERSION, 0x13])?;
        Self::check_status(&r, "CancelSettings")?;
        self.persistence = PersistenceState::Saved;
        Ok(())
    }

    pub fn set_audio(&mut self, muted: bool, volume: u8, preset: u8) -> Result<(), Box<dyn Error>> {
        let r = self.transport.command(
            CMD_AUDIO,
            &[PROTOCOL_VERSION, 0x02, u8::from(muted), volume, preset],
        )?;
        Self::check_status(&r, "SetAudio")
    }

    pub fn preview_audio(&mut self, preset: u8) -> Result<(), Box<dyn Error>> {
        let r = self
            .transport
            .command(CMD_AUDIO, &[PROTOCOL_VERSION, 0x03, preset])?;
        Self::check_status(&r, "PreviewAudio")
    }

    pub fn subscribe_telemetry(&mut self, keys: &[u16]) -> Result<u16, Box<dyn Error>> {
        if keys.len() > 12 {
            return Err("At most 12 keys can be subscribed per telemetry frame".into());
        }
        let mut req = Vec::with_capacity(2 + keys.len() * 2);
        req.push(PROTOCOL_VERSION);
        req.push(keys.len() as u8);
        for &k in keys {
            req.extend_from_slice(&k.to_le_bytes());
        }
        let r = self.transport.command(CMD_TELEMETRY_CTRL, &req)?;
        Self::check_status(&r, "SubscribeTelemetry")?;
        Ok(u16::from_le_bytes([r[1], r[2]]))
    }

    pub fn enter_dfu(&mut self) -> Result<(), Box<dyn Error>> {
        let _ = self.transport.command(CMD_FLASH_MODE, &[])?;
        Ok(())
    }
}

/// Inspect a `KIIBLD01` signed DFU image header and confirm it matches the connected Keystone board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedUpdateInfo {
    pub target: u32,
    pub version: u32,
    pub address: u32,
    pub payload_len: u32,
}

pub fn verify_signed_update_for_device(
    image: &[u8],
    variant: BoardVariant,
) -> Result<SignedUpdateInfo, Box<dyn Error>> {
    // KIIBLD01 (8) + target(4) + version(4) + address(4) + len(4) + sha256(32) + sig(64) = 120 B header
    if image.len() < 120 || &image[0..8] != b"KIIBLD01" {
        return Err("Not a valid KIIBLD01 signed update image".into());
    }
    let target = u32::from_le_bytes(image[8..12].try_into().unwrap());
    let version = u32::from_le_bytes(image[12..16].try_into().unwrap());
    let address = u32::from_le_bytes(image[16..20].try_into().unwrap());
    let payload_len = u32::from_le_bytes(image[20..24].try_into().unwrap());
    if image.len() != 120 + payload_len as usize {
        return Err("Signed image payload length does not match file size".into());
    }
    let expected = variant.expected_dfu_target();
    if target != expected {
        return Err(format!(
            "Board mismatch: signed image target {target:#010x} does not match {} ({expected:#010x})",
            variant.label()
        )
        .into());
    }
    if address != 0x0040_4000 || payload_len > 464 * 1024 {
        return Err(
            "Signed image address or size exceeds Keystone 464 KiB application slot".into(),
        );
    }
    Ok(SignedUpdateInfo {
        target,
        version,
        address,
        payload_len,
    })
}

/// Deterministic application profile manager (Manual override > App match > Default).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeystoneProfile {
    pub name: String,
    pub app_match: Option<String>,
    pub default_press: u16,
    pub default_release: u16,
    pub key_overrides: BTreeMap<u16, (u16, u16)>,
    pub audio_muted: bool,
    pub audio_preset: u8,
}

impl KeystoneProfile {
    /// Export profile as deterministic, human-editable JSON.
    pub fn to_json(&self) -> String {
        let mut overrides = String::new();
        for (idx, (sw, (p, r))) in self.key_overrides.iter().enumerate() {
            if idx > 0 {
                overrides.push(',');
            }
            overrides.push_str(&format!("\"{sw}\":[{p},{r}]"));
        }
        let app_field = match &self.app_match {
            Some(a) => format!("\"{}\"", a.replace('"', "")),
            None => "null".to_owned(),
        };
        format!(
            "{{\"schema\":1,\"name\":\"{}\",\"app_match\":{},\"default_press\":{},\"default_release\":{},\"audio_muted\":{},\"audio_preset\":{},\"key_overrides\":{{{}}}}}\n",
            self.name.replace('"', ""),
            app_field,
            self.default_press,
            self.default_release,
            self.audio_muted,
            self.audio_preset,
            overrides
        )
    }

    /// Parse a JSON profile produced by `to_json()` with strict validation.
    pub fn from_json(input: &str) -> Result<Self, Box<dyn Error>> {
        fn extract_str<'a>(s: &'a str, key: &str) -> Option<&'a str> {
            let pat = format!("\"{key}\":\"");
            let start = s.find(&pat)? + pat.len();
            let rest = &s[start..];
            let end = rest.find('"')?;
            Some(&rest[..end])
        }
        fn extract_u16(s: &str, key: &str) -> Option<u16> {
            let pat = format!("\"{key}\":");
            let start = s.find(&pat)? + pat.len();
            let digits: String = s[start..]
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            digits.parse().ok()
        }
        fn extract_bool(s: &str, key: &str) -> Option<bool> {
            let pat = format!("\"{key}\":");
            let start = s.find(&pat)? + pat.len();
            let rest = s[start..].trim_start();
            if rest.starts_with("true") {
                Some(true)
            } else if rest.starts_with("false") {
                Some(false)
            } else {
                None
            }
        }
        let name = extract_str(input, "name").unwrap_or("Imported").to_owned();
        let app_match = extract_str(input, "app_match").map(ToOwned::to_owned);
        let default_press = extract_u16(input, "default_press").ok_or("Missing default_press")?;
        let default_release =
            extract_u16(input, "default_release").ok_or("Missing default_release")?;
        if default_press == 0
            || default_press > FULL_TRAVEL
            || default_release >= default_press
            || default_press - default_release < MIN_HYSTERESIS
        {
            return Err("Invalid press/release thresholds in profile JSON".into());
        }
        let audio_muted = extract_bool(input, "audio_muted").unwrap_or(true);
        let audio_preset = extract_u16(input, "audio_preset").unwrap_or(1).min(4) as u8;
        let mut key_overrides = BTreeMap::new();
        if let Some(pos) = input.find("\"key_overrides\":{") {
            let rest = &input[pos + "\"key_overrides\":{".len()..];
            if let Some(end) = rest.find('}') {
                let body = rest[..end].trim();
                if !body.is_empty() {
                    for entry in body.split("],") {
                        let clean = entry.trim().trim_end_matches(']');
                        if let Some((k, v)) = clean.split_once(":[") {
                            let sw: u16 = k.trim().trim_matches('"').parse()?;
                            let mut nums = v.split(',');
                            let p: u16 = nums.next().ok_or("bad override")?.trim().parse()?;
                            let r: u16 = nums.next().ok_or("bad override")?.trim().parse()?;
                            key_overrides.insert(sw, (p, r));
                        }
                    }
                }
            }
        }
        Ok(Self {
            name,
            app_match,
            default_press,
            default_release,
            key_overrides,
            audio_muted,
            audio_preset,
        })
    }
}

pub struct ProfileManager {
    pub default_profile: KeystoneProfile,
    pub app_profiles: Vec<KeystoneProfile>,
    pub manual_override: Option<String>,
}

impl ProfileManager {
    pub fn resolve(&self, foreground_app: Option<&str>) -> &KeystoneProfile {
        if let Some(ref manual) = self.manual_override
            && let Some(p) = self.find_by_name(manual)
        {
            return p;
        }
        if let Some(app) = foreground_app {
            let lower = app.to_ascii_lowercase();
            if let Some(p) = self.app_profiles.iter().find(|p| {
                p.app_match
                    .as_deref()
                    .is_some_and(|m| lower.contains(&m.to_ascii_lowercase()))
            }) {
                return p;
            }
        }
        &self.default_profile
    }

    fn find_by_name(&self, name: &str) -> Option<&KeystoneProfile> {
        if self.default_profile.name == name {
            return Some(&self.default_profile);
        }
        self.app_profiles.iter().find(|p| p.name == name)
    }
}

/// Virtual analog gamepad mapper producing 10-byte reports matching `virtual_hid::JOYSTICK`
/// (4 signed 16-bit axes + 16 buttons), with deadzone, response curve, and neutralization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseCurve {
    Linear,
    Quadratic,
}

#[derive(Clone, Copy, Debug)]
pub struct GamepadConfig {
    pub deadzone: u16,
    pub curve: ResponseCurve,
    pub left_x_neg: u16, // e.g. A
    pub left_x_pos: u16, // e.g. D
    pub left_y_neg: u16, // e.g. W
    pub left_y_pos: u16, // e.g. S
    pub throttle_pos: u16,
    pub brake_pos: u16,
}

impl Default for GamepadConfig {
    fn default() -> Self {
        Self {
            deadzone: 200,
            curve: ResponseCurve::Linear,
            left_x_neg: 65,   // A (Fullsize S65)
            left_x_pos: 67,   // D (Fullsize S67)
            left_y_neg: 45,   // W (Fullsize S45)
            left_y_pos: 66,   // S (Fullsize S66)
            throttle_pos: 46, // E
            brake_pos: 44,    // Q
        }
    }
}

pub struct AnalogGamepadMapper {
    pub config: GamepadConfig,
}

impl AnalogGamepadMapper {
    pub fn neutral_report() -> [u8; 10] {
        [0u8; 10]
    }

    fn shape(&self, travel: u16) -> i16 {
        let dz = self.config.deadzone.min(FULL_TRAVEL - 1);
        if travel <= dz {
            return 0;
        }
        let norm = ((u32::from(travel - dz) * 32767) / u32::from(FULL_TRAVEL - dz)).min(32767);
        let curved = match self.config.curve {
            ResponseCurve::Linear => norm,
            ResponseCurve::Quadratic => (norm * norm) / 32767,
        };
        curved as i16
    }

    /// Map live key travel values to a 10-byte HID Joystick report (`[lx, ly, rz, rx, buttons]`).
    pub fn map_frame(&self, travel: &BTreeMap<u16, u16>, buttons: u16) -> [u8; 10] {
        let get = |sw: u16| self.shape(travel.get(&sw).copied().unwrap_or(0));
        let lx = get(self.config.left_x_pos).saturating_sub(get(self.config.left_x_neg));
        let ly = get(self.config.left_y_pos).saturating_sub(get(self.config.left_y_neg));
        let rx = get(self.config.throttle_pos);
        let ry = get(self.config.brake_pos);
        let mut out = [0u8; 10];
        out[0..2].copy_from_slice(&lx.to_le_bytes());
        out[2..4].copy_from_slice(&ly.to_le_bytes());
        out[4..6].copy_from_slice(&rx.to_le_bytes());
        out[6..8].copy_from_slice(&ry.to_le_bytes());
        out[8..10].copy_from_slice(&buttons.to_le_bytes());
        out
    }
}

/// Concrete creative-application local adapter (e.g. Blender / Krita / DaVinci / OBS local control).
/// Converts continuous analog key travel into normalized `0.0..=1.0` JSON-line control messages.
pub struct CreativeControlAdapter {
    pub channel_name: String,
    pub scancode: u16,
    pub deadzone: u16,
    last_emitted: u16,
    min_delta: u16,
}

impl CreativeControlAdapter {
    pub fn new(
        channel_name: impl Into<String>,
        scancode: u16,
        deadzone: u16,
        min_delta: u16,
    ) -> Self {
        Self {
            channel_name: channel_name.into(),
            scancode,
            deadzone,
            last_emitted: 0,
            min_delta,
        }
    }

    pub fn update(&mut self, travel: u16) -> Option<String> {
        let eff = travel.saturating_sub(self.deadzone);
        let span = FULL_TRAVEL.saturating_sub(self.deadzone).max(1);
        let scaled = ((u32::from(eff) * 1000) / u32::from(span)).min(1000) as u16;
        if scaled != 0 && scaled != 1000 && scaled.abs_diff(self.last_emitted) < self.min_delta {
            return None;
        }
        if scaled == self.last_emitted {
            return None;
        }
        self.last_emitted = scaled;
        Some(format!(
            "{{\"channel\":\"{}\",\"scancode\":{},\"value\":{:.3}}}",
            self.channel_name,
            self.scancode,
            f64::from(scaled) / 1000.0
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_tracks_staged_applied_saved_and_rejects_mismatched_dfu_board() {
        let sim = SimulatedTransport::new(BoardVariant::Fullsize);
        let mut client = KeystoneClient::new(sim);
        let caps = client.capabilities().unwrap();
        assert_eq!(caps.variant, BoardVariant::Fullsize);
        assert_eq!(caps.max_scancode, 115);
        assert_eq!(caps.dfu_pid, 0x0026);
        assert_eq!(client.persistence, PersistenceState::Saved);

        client.stage_default_thresholds(1500, 1200).unwrap();
        assert_eq!(client.persistence, PersistenceState::StagedUnapplied);
        client.apply().unwrap();
        assert_eq!(client.persistence, PersistenceState::AppliedVolatile);
        assert_eq!(client.read_settings().unwrap().generation, 0);

        let generation = client.commit().unwrap();
        assert_eq!(generation, 1);
        assert_eq!(client.persistence, PersistenceState::Saved);

        // Build mock KIIBLD01 images for FS (valid) and TKL (mismatched)
        let mut fs_img = vec![0u8; 120 + 16];
        fs_img[0..8].copy_from_slice(b"KIIBLD01");
        fs_img[8..12].copy_from_slice(&TARGET_KEYSTONE_FS.to_le_bytes());
        fs_img[12..16].copy_from_slice(&1u32.to_le_bytes());
        fs_img[16..20].copy_from_slice(&0x0040_4000u32.to_le_bytes());
        fs_img[20..24].copy_from_slice(&16u32.to_le_bytes());
        assert!(verify_signed_update_for_device(&fs_img, BoardVariant::Fullsize).is_ok());
        assert!(verify_signed_update_for_device(&fs_img, BoardVariant::Tkl).is_err());
    }

    #[test]
    fn profile_manager_enforces_manual_over_app_over_default_priority() {
        let mk = |name: &str, app: Option<&str>, p: u16| KeystoneProfile {
            name: name.into(),
            app_match: app.map(Into::into),
            default_press: p,
            default_release: p - 200,
            key_overrides: BTreeMap::new(),
            audio_muted: true,
            audio_preset: 1,
        };
        let mut mgr = ProfileManager {
            default_profile: mk("Typing", None, 1600),
            app_profiles: vec![
                mk("FPS", Some("cs2"), 600),
                mk("Blender", Some("blender"), 1200),
            ],
            manual_override: None,
        };
        assert_eq!(mgr.resolve(None).name, "Typing");
        assert_eq!(mgr.resolve(Some("cs2.exe")).name, "FPS");
        assert_eq!(mgr.resolve(Some("Blender 4.2")).name, "Blender");
        mgr.manual_override = Some("Typing".into());
        assert_eq!(mgr.resolve(Some("cs2.exe")).name, "Typing");
    }

    #[test]
    fn virtual_gamepad_applies_deadzone_curve_socd_and_neutralizes() {
        let mapper = AnalogGamepadMapper {
            config: GamepadConfig {
                curve: ResponseCurve::Quadratic,
                ..GamepadConfig::default()
            },
        };
        let mut travel = BTreeMap::new();
        travel.insert(67, 150); // inside deadzone (200)
        assert_eq!(
            mapper.map_frame(&travel, 0),
            AnalogGamepadMapper::neutral_report()
        );

        travel.insert(67, 4000); // full D -> +32767
        let rep = mapper.map_frame(&travel, 0x0001);
        assert_eq!(i16::from_le_bytes([rep[0], rep[1]]), 32767);
        assert_eq!(u16::from_le_bytes([rep[8], rep[9]]), 1);

        // Opposing A + D equal travel -> neutral X = 0
        travel.insert(65, 4000);
        let socd = mapper.map_frame(&travel, 0);
        assert_eq!(i16::from_le_bytes([socd[0], socd[1]]), 0);
    }

    #[test]
    fn creative_control_adapter_emits_bounded_json_with_deadzone_and_hysteresis() {
        let mut adapter = CreativeControlAdapter::new("brush_pressure", 45, 200, 25);
        assert_eq!(adapter.update(100), None); // deadzone
        let msg = adapter.update(2100).unwrap();
        assert!(msg.contains("\"channel\":\"brush_pressure\""));
        assert!(msg.contains("\"value\":0.500"));
        assert_eq!(adapter.update(2110), None); // below min_delta
        let zero = adapter.update(0).unwrap();
        assert!(zero.contains("\"value\":0.000"));
    }

    #[test]
    fn profile_json_round_trips_defaults_and_key_overrides() {
        let mut ov = BTreeMap::new();
        ov.insert(1, (800, 600));
        ov.insert(45, (500, 300));
        let prof = KeystoneProfile {
            name: "FPS".into(),
            app_match: Some("cs2".into()),
            default_press: 1200,
            default_release: 1000,
            key_overrides: ov,
            audio_muted: false,
            audio_preset: 2,
        };
        let json = prof.to_json();
        let parsed = KeystoneProfile::from_json(&json).unwrap();
        assert_eq!(parsed, prof);
    }

    #[test]
    fn client_full_lifecycle_cancel_audio_telemetry_health_and_errors() {
        assert_eq!(BoardVariant::from_u8(1), Some(BoardVariant::Fullsize));
        assert_eq!(BoardVariant::from_u8(2), Some(BoardVariant::Tkl));
        assert_eq!(BoardVariant::from_u8(99), None);
        assert_eq!(
            BoardVariant::Fullsize.expected_dfu_target(),
            TARGET_KEYSTONE_FS
        );
        assert_eq!(BoardVariant::Tkl.expected_dfu_target(), TARGET_KEYSTONE_TKL);
        assert!(BoardVariant::Fullsize.label().contains("Fullsize"));
        assert!(BoardVariant::Tkl.label().contains("TKL"));

        let mut client = KeystoneClient::new(SimulatedTransport::new(BoardVariant::Tkl));
        let caps = client.capabilities().unwrap();
        assert_eq!(caps.variant, BoardVariant::Tkl);
        assert_eq!(caps.max_scancode, 94);

        let health = client.health().unwrap();
        assert_eq!(health.unhealthy_keys, 0);
        assert!(health.mcu_temp_current > 0);

        client.recalibrate(None).unwrap();
        client.recalibrate(Some(1)).unwrap();

        client.stage_default_thresholds(1400, 1100).unwrap();
        client.stage_key_override(45, 700, 500).unwrap();
        assert!(client.stage_key_override(0, 700, 500).is_err());
        assert!(client.stage_key_override(45, 700, 680).is_err());
        assert!(client.stage_default_thresholds(500, 600).is_err());
        assert!(client.stage_default_thresholds(700, 680).is_err());
        client.cancel().unwrap();
        assert_eq!(client.persistence, PersistenceState::Saved);

        client.set_audio(false, 128, 3).unwrap();
        client.preview_audio(3).unwrap();

        let epoch = client.subscribe_telemetry(&[45, 65, 67]).unwrap();
        assert_eq!(epoch, 2);
        let frame = client.transport.read_telemetry(50).unwrap().unwrap();
        assert_eq!(frame.keys.len(), 3);
        assert!(parse_telemetry_frame(&[0u8; 4]).is_none());

        client.subscribe_telemetry(&[]).unwrap();
        assert!(client.transport.read_telemetry(50).unwrap().is_none());

        client.enter_dfu().unwrap();

        // DFU manifest error branches
        assert!(verify_signed_update_for_device(&[0u8; 16], BoardVariant::Fullsize).is_err());
        let mut bad_magic = vec![0u8; 128];
        bad_magic[0..8].copy_from_slice(b"BADMAGIC");
        assert!(verify_signed_update_for_device(&bad_magic, BoardVariant::Fullsize).is_err());
        let mut truncated = vec![0u8; 128];
        truncated[0..8].copy_from_slice(b"KIIBLD01");
        truncated[8..12].copy_from_slice(&TARGET_KEYSTONE_FS.to_le_bytes());
        truncated[20..24].copy_from_slice(&500u32.to_le_bytes());
        assert!(verify_signed_update_for_device(&truncated, BoardVariant::Fullsize).is_err());

        // Exercise remaining SimulatedTransport subcommands and status codes
        let mut sim = SimulatedTransport::new(BoardVariant::Fullsize);
        assert_eq!(sim.command(CMD_HEALTH, &[1, 0x99]).unwrap(), vec![0x02]);
        assert_eq!(
            sim.command(CMD_SETTINGS, &[1, 0x04, 45, 0]).unwrap(),
            vec![0x00]
        );
        assert_eq!(
            sim.command(CMD_SETTINGS, &[1, 0x05, 0, 100, 2, 0]).unwrap(),
            vec![0x00]
        );
        assert_eq!(
            sim.command(CMD_SETTINGS, &[1, 0x05, 0, 100, 9, 0]).unwrap(),
            vec![0x03]
        );
        assert_eq!(
            sim.command(CMD_SETTINGS, &[1, 0x06, 1]).unwrap(),
            vec![0x00]
        );
        assert_eq!(
            sim.command(CMD_SETTINGS, &[1, 0x06, 9]).unwrap(),
            vec![0x03]
        );
        assert_eq!(sim.command(CMD_SETTINGS, &[1, 0x10]).unwrap(), vec![0x00]);
        assert_eq!(
            sim.command(CMD_SETTINGS, &[1, 0x14, 1]).unwrap(),
            vec![0x00]
        );
        assert_eq!(sim.command(CMD_SETTINGS, &[1, 0x99]).unwrap(), vec![0x02]);
        assert_eq!(sim.command(CMD_AUDIO, &[1, 0x01]).unwrap()[0], 0x00);
        assert_eq!(sim.command(CMD_AUDIO, &[1, 0x99]).unwrap(), vec![0x02]);
        assert_eq!(sim.command(0x9999, &[]).unwrap(), vec![0x05]);
    }

    #[test]
    fn gamepad_curves_and_profile_error_paths() {
        let mut travel = BTreeMap::new();
        travel.insert(45, 2200);
        travel.insert(66, 1000);
        travel.insert(65, 2500);
        travel.insert(67, 500);
        travel.insert(26, 3000);
        travel.insert(46, 3500);
        for curve in [ResponseCurve::Linear, ResponseCurve::Quadratic] {
            let mapper = AnalogGamepadMapper {
                config: GamepadConfig {
                    curve,
                    ..GamepadConfig::default()
                },
            };
            let rep = mapper.map_frame(&travel, 0x1234);
            assert_eq!(u16::from_le_bytes([rep[8], rep[9]]), 0x1234);
        }

        // Profile JSON error paths & manual override fallback
        assert!(KeystoneProfile::from_json("{}").is_err());
        let prof_no_app = KeystoneProfile {
            name: "Default".into(),
            app_match: None,
            default_press: 1600,
            default_release: 1300,
            key_overrides: BTreeMap::new(),
            audio_muted: true,
            audio_preset: 1,
        };
        let parsed = KeystoneProfile::from_json(&prof_no_app.to_json()).unwrap();
        assert_eq!(parsed.app_match, None);
        let mgr = ProfileManager {
            default_profile: prof_no_app.clone(),
            app_profiles: vec![],
            manual_override: Some("NonExistent".into()),
        };
        assert_eq!(mgr.resolve(None).name, "Default");
    }
}
