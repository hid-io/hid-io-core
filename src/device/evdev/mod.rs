#![cfg(all(feature = "dev-capture", target_os = "linux"))]
/* Copyright (C) 2020-2022 by Jacob Alexander
 *
 * This file is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This file is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this file.  If not, see <http://www.gnu.org/licenses/>.
 */

// ----- Crates -----

use crate::api::common_capnp;
use crate::api::Endpoint;
use crate::api::EvdevInfo;
use crate::mailbox;
use crate::module::vhid;
use evdev_rs::DeviceWrapper;
use hid_io_protocol::*;

/// Map an evdev key to its HID usage. Linux codes outside the mapped HID pages
/// have no interchangeable wire representation.
fn evdev2basehid(code: evdev_rs::enums::EventCode) -> std::io::Result<(HidIoCommandId, u16)> {
    use evdev_rs::enums::{EventCode::EV_KEY, EV_KEY::*};
    use HidIoCommandId::{HidConsumerCtrl, HidKeyboard, HidSystemCtrl};

    Ok(match code {
        EV_KEY(KEY_ESC) => (HidKeyboard, 0x29),
        EV_KEY(KEY_1) => (HidKeyboard, 0x1E),
        EV_KEY(KEY_2) => (HidKeyboard, 0x1F),
        EV_KEY(KEY_3) => (HidKeyboard, 0x20),
        EV_KEY(KEY_4) => (HidKeyboard, 0x21),
        EV_KEY(KEY_5) => (HidKeyboard, 0x22),
        EV_KEY(KEY_6) => (HidKeyboard, 0x23),
        EV_KEY(KEY_7) => (HidKeyboard, 0x24),
        EV_KEY(KEY_8) => (HidKeyboard, 0x25),
        EV_KEY(KEY_9) => (HidKeyboard, 0x26),
        EV_KEY(KEY_0) => (HidKeyboard, 0x27),
        EV_KEY(KEY_MINUS) => (HidKeyboard, 0x2D),
        EV_KEY(KEY_EQUAL) => (HidKeyboard, 0x2E),
        EV_KEY(KEY_BACKSPACE) => (HidKeyboard, 0x2A),
        EV_KEY(KEY_TAB) => (HidKeyboard, 0x2B),
        EV_KEY(KEY_Q) => (HidKeyboard, 0x14),
        EV_KEY(KEY_W) => (HidKeyboard, 0x1A),
        EV_KEY(KEY_E) => (HidKeyboard, 0x08),
        EV_KEY(KEY_R) => (HidKeyboard, 0x15),
        EV_KEY(KEY_T) => (HidKeyboard, 0x17),
        EV_KEY(KEY_Y) => (HidKeyboard, 0x1C),
        EV_KEY(KEY_U) => (HidKeyboard, 0x18),
        EV_KEY(KEY_I) => (HidKeyboard, 0x0C),
        EV_KEY(KEY_O) => (HidKeyboard, 0x12),
        EV_KEY(KEY_P) => (HidKeyboard, 0x13),
        EV_KEY(KEY_LEFTBRACE) => (HidKeyboard, 0x2F),
        EV_KEY(KEY_RIGHTBRACE) => (HidKeyboard, 0x30),
        EV_KEY(KEY_ENTER) => (HidKeyboard, 0x28),
        EV_KEY(KEY_LEFTCTRL) => (HidKeyboard, 0xE0),
        EV_KEY(KEY_A) => (HidKeyboard, 0x04),
        EV_KEY(KEY_S) => (HidKeyboard, 0x16),
        EV_KEY(KEY_D) => (HidKeyboard, 0x07),
        EV_KEY(KEY_F) => (HidKeyboard, 0x09),
        EV_KEY(KEY_G) => (HidKeyboard, 0x0A),
        EV_KEY(KEY_H) => (HidKeyboard, 0x0B),
        EV_KEY(KEY_J) => (HidKeyboard, 0x0D),
        EV_KEY(KEY_K) => (HidKeyboard, 0x0E),
        EV_KEY(KEY_L) => (HidKeyboard, 0x0F),
        EV_KEY(KEY_SEMICOLON) => (HidKeyboard, 0x33),
        EV_KEY(KEY_APOSTROPHE) => (HidKeyboard, 0x34),
        EV_KEY(KEY_GRAVE) => (HidKeyboard, 0x35),
        EV_KEY(KEY_LEFTSHIFT) => (HidKeyboard, 0xE1),
        EV_KEY(KEY_BACKSLASH) => (HidKeyboard, 0x31),
        EV_KEY(KEY_Z) => (HidKeyboard, 0x1D),
        EV_KEY(KEY_X) => (HidKeyboard, 0x1B),
        EV_KEY(KEY_C) => (HidKeyboard, 0x06),
        EV_KEY(KEY_V) => (HidKeyboard, 0x19),
        EV_KEY(KEY_B) => (HidKeyboard, 0x05),
        EV_KEY(KEY_N) => (HidKeyboard, 0x11),
        EV_KEY(KEY_M) => (HidKeyboard, 0x10),
        EV_KEY(KEY_COMMA) => (HidKeyboard, 0x36),
        EV_KEY(KEY_DOT) => (HidKeyboard, 0x37),
        EV_KEY(KEY_SLASH) => (HidKeyboard, 0x38),
        EV_KEY(KEY_RIGHTSHIFT) => (HidKeyboard, 0xE5),
        EV_KEY(KEY_KPASTERISK) => (HidKeyboard, 0x55),
        EV_KEY(KEY_LEFTALT) => (HidKeyboard, 0xE2),
        EV_KEY(KEY_SPACE) => (HidKeyboard, 0x2C),
        EV_KEY(KEY_CAPSLOCK) => (HidKeyboard, 0x39),
        EV_KEY(KEY_F1) => (HidKeyboard, 0x3A),
        EV_KEY(KEY_F2) => (HidKeyboard, 0x3B),
        EV_KEY(KEY_F3) => (HidKeyboard, 0x3C),
        EV_KEY(KEY_F4) => (HidKeyboard, 0x3D),
        EV_KEY(KEY_F5) => (HidKeyboard, 0x3E),
        EV_KEY(KEY_F6) => (HidKeyboard, 0x3F),
        EV_KEY(KEY_F7) => (HidKeyboard, 0x40),
        EV_KEY(KEY_F8) => (HidKeyboard, 0x41),
        EV_KEY(KEY_F9) => (HidKeyboard, 0x42),
        EV_KEY(KEY_F10) => (HidKeyboard, 0x43),
        EV_KEY(KEY_NUMLOCK) => (HidKeyboard, 0x53),
        EV_KEY(KEY_SCROLLLOCK) => (HidKeyboard, 0x47),
        EV_KEY(KEY_KP7) => (HidKeyboard, 0x5F),
        EV_KEY(KEY_KP8) => (HidKeyboard, 0x60),
        EV_KEY(KEY_KP9) => (HidKeyboard, 0x61),
        EV_KEY(KEY_KPMINUS) => (HidKeyboard, 0x56),
        EV_KEY(KEY_KP4) => (HidKeyboard, 0x5C),
        EV_KEY(KEY_KP5) => (HidKeyboard, 0x5D),
        EV_KEY(KEY_KP6) => (HidKeyboard, 0x5E),
        EV_KEY(KEY_KPPLUS) => (HidKeyboard, 0x57),
        EV_KEY(KEY_KP1) => (HidKeyboard, 0x59),
        EV_KEY(KEY_KP2) => (HidKeyboard, 0x5A),
        EV_KEY(KEY_KP3) => (HidKeyboard, 0x5B),
        EV_KEY(KEY_KP0) => (HidKeyboard, 0x62),
        EV_KEY(KEY_KPDOT) => (HidKeyboard, 0x63),
        EV_KEY(KEY_ZENKAKUHANKAKU) => (HidKeyboard, 0x94),
        EV_KEY(KEY_102ND) => (HidKeyboard, 0x64),
        EV_KEY(KEY_F11) => (HidKeyboard, 0x44),
        EV_KEY(KEY_F12) => (HidKeyboard, 0x45),
        EV_KEY(KEY_KATAKANA) => (HidKeyboard, 0x92),
        EV_KEY(KEY_HIRAGANA) => (HidKeyboard, 0x93),
        EV_KEY(KEY_HENKAN) => (HidKeyboard, 0x8A),
        EV_KEY(KEY_KATAKANAHIRAGANA) => (HidKeyboard, 0x88),
        EV_KEY(KEY_MUHENKAN) => (HidKeyboard, 0x8B),
        EV_KEY(KEY_KPENTER) => (HidKeyboard, 0x58),
        EV_KEY(KEY_RIGHTCTRL) => (HidKeyboard, 0xE4),
        EV_KEY(KEY_KPSLASH) => (HidKeyboard, 0x54),
        EV_KEY(KEY_SYSRQ) => (HidKeyboard, 0x9A),
        EV_KEY(KEY_RIGHTALT) => (HidKeyboard, 0xE6),
        EV_KEY(KEY_HOME) => (HidKeyboard, 0x4A),
        EV_KEY(KEY_UP) => (HidKeyboard, 0x52),
        EV_KEY(KEY_PAGEUP) => (HidKeyboard, 0x4B),
        EV_KEY(KEY_LEFT) => (HidKeyboard, 0x50),
        EV_KEY(KEY_RIGHT) => (HidKeyboard, 0x4F),
        EV_KEY(KEY_END) => (HidKeyboard, 0x4D),
        EV_KEY(KEY_DOWN) => (HidKeyboard, 0x51),
        EV_KEY(KEY_PAGEDOWN) => (HidKeyboard, 0x4E),
        EV_KEY(KEY_INSERT) => (HidKeyboard, 0x49),
        EV_KEY(KEY_DELETE) => (HidKeyboard, 0x4C),
        EV_KEY(KEY_MUTE) => (HidKeyboard, 0x7F),
        EV_KEY(KEY_VOLUMEDOWN) => (HidKeyboard, 0x81),
        EV_KEY(KEY_VOLUMEUP) => (HidKeyboard, 0x80),
        EV_KEY(KEY_POWER) => (HidConsumerCtrl, 0x030),
        EV_KEY(KEY_KPEQUAL) => (HidKeyboard, 0x67),
        EV_KEY(KEY_KPPLUSMINUS) => (HidKeyboard, 0xD7),
        EV_KEY(KEY_PAUSE) => (HidKeyboard, 0x48),
        EV_KEY(KEY_KPCOMMA) => (HidKeyboard, 0x85),
        EV_KEY(KEY_HANGEUL) => (HidKeyboard, 0x90),
        EV_KEY(KEY_HANJA) => (HidKeyboard, 0x91),
        EV_KEY(KEY_YEN) => (HidKeyboard, 0x89),
        EV_KEY(KEY_LEFTMETA) => (HidKeyboard, 0xE3),
        EV_KEY(KEY_RIGHTMETA) => (HidKeyboard, 0xE7),
        EV_KEY(KEY_STOP) => (HidKeyboard, 0x78),
        EV_KEY(KEY_AGAIN) => (HidKeyboard, 0x79),
        EV_KEY(KEY_UNDO) => (HidKeyboard, 0x7A),
        EV_KEY(KEY_COPY) => (HidKeyboard, 0x7C),
        EV_KEY(KEY_OPEN) => (HidConsumerCtrl, 0x202),
        EV_KEY(KEY_PASTE) => (HidKeyboard, 0x7D),
        EV_KEY(KEY_FIND) => (HidKeyboard, 0x7E),
        EV_KEY(KEY_CUT) => (HidKeyboard, 0x7B),
        EV_KEY(KEY_HELP) => (HidKeyboard, 0x75),
        EV_KEY(KEY_MENU) => (HidKeyboard, 0x76),
        EV_KEY(KEY_CALC) => (HidConsumerCtrl, 0x192),
        EV_KEY(KEY_SETUP) => (HidSystemCtrl, 0xA2),
        EV_KEY(KEY_SLEEP) => (HidSystemCtrl, 0x82),
        EV_KEY(KEY_WAKEUP) => (HidSystemCtrl, 0x83),
        EV_KEY(KEY_KPLEFTPAREN) => (HidKeyboard, 0xB6),
        EV_KEY(KEY_KPRIGHTPAREN) => (HidKeyboard, 0xB7),
        EV_KEY(KEY_F13) => (HidKeyboard, 0x68),
        EV_KEY(KEY_F14) => (HidKeyboard, 0x69),
        EV_KEY(KEY_F15) => (HidKeyboard, 0x6A),
        EV_KEY(KEY_F16) => (HidKeyboard, 0x6B),
        EV_KEY(KEY_F17) => (HidKeyboard, 0x6C),
        EV_KEY(KEY_F18) => (HidKeyboard, 0x6D),
        EV_KEY(KEY_F19) => (HidKeyboard, 0x6E),
        EV_KEY(KEY_F20) => (HidKeyboard, 0x6F),
        EV_KEY(KEY_F21) => (HidKeyboard, 0x70),
        EV_KEY(KEY_F22) => (HidKeyboard, 0x71),
        EV_KEY(KEY_F23) => (HidKeyboard, 0x72),
        EV_KEY(KEY_F24) => (HidKeyboard, 0x73),
        EV_KEY(KEY_RO) => (HidKeyboard, 0x87),
        EV_KEY(KEY_KPJPCOMMA) => (HidKeyboard, 0x8c),
        EV_KEY(KEY_COMPOSE) => (HidKeyboard, 0x65),
        EV_KEY(KEY_PROPS) => (HidKeyboard, 0x76),
        EV_KEY(KEY_FRONT) => (HidKeyboard, 0x77),
        EV_KEY(KEY_ALTERASE) => (HidKeyboard, 0x99),
        EV_KEY(KEY_CANCEL) => (HidKeyboard, 0x9b),
        EV_KEY(KEY_CLEAR) => (HidKeyboard, 0x9c),
        EV_KEY(KEY_PLAYPAUSE) => (HidConsumerCtrl, 0xcd),
        EV_KEY(KEY_STOPCD) => (HidConsumerCtrl, 0xb7),
        EV_KEY(KEY_PREVIOUSSONG) => (HidConsumerCtrl, 0xb6),
        EV_KEY(KEY_NEXTSONG) => (HidConsumerCtrl, 0xb5),
        EV_KEY(KEY_EJECTCD) => (HidConsumerCtrl, 0xb8),
        EV_KEY(KEY_RECORD) => (HidConsumerCtrl, 0xb2),
        EV_KEY(KEY_REWIND) => (HidConsumerCtrl, 0xb4),
        EV_KEY(KEY_FASTFORWARD) => (HidConsumerCtrl, 0xb3),
        EV_KEY(KEY_MAIL) => (HidConsumerCtrl, 0x18a),
        EV_KEY(KEY_BACK) => (HidConsumerCtrl, 0x224),
        EV_KEY(KEY_FORWARD) => (HidConsumerCtrl, 0x225),
        EV_KEY(KEY_REFRESH) => (HidConsumerCtrl, 0x227),
        EV_KEY(KEY_BOOKMARKS) => (HidConsumerCtrl, 0x22a),
        EV_KEY(KEY_HOMEPAGE) => (HidConsumerCtrl, 0x223),
        EV_KEY(KEY_SEARCH) => (HidConsumerCtrl, 0x221),
        EV_KEY(KEY_BRIGHTNESSUP) => (HidConsumerCtrl, 0x6f),
        EV_KEY(KEY_BRIGHTNESSDOWN) => (HidConsumerCtrl, 0x70),
        EV_KEY(KEY_CHANNELUP) => (HidConsumerCtrl, 0x9c),
        EV_KEY(KEY_CHANNELDOWN) => (HidConsumerCtrl, 0x9d),
        _ => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("No HID usage for evdev code {code}"),
            ))
        }
    })
}

/// Device state container for evdev devices
pub struct EvdevDevice {
    mailbox: mailbox::Mailbox,
    uid: u64,
    endpoint: Endpoint,
    fd_path: String,
}

impl EvdevDevice {
    pub fn new(mailbox: mailbox::Mailbox, fd_path: String) -> std::io::Result<EvdevDevice> {
        // We query evdev here for information, but we don't grab the input until running process()
        // Initialize new evdev handle
        let file = std::fs::File::open(fd_path.clone())?;
        let device = evdev_rs::Device::new_from_file(file)?;

        // Determine type of device
        let devtype = device_type(&device, fd_path.clone())?;

        // Assign uid to newly created device (need path location for uniqueness)
        let mut evdev_info = EvdevInfo::new(device);
        let uid = mailbox
            .clone()
            .assign_uid(evdev_info.key(), fd_path.clone())
            .unwrap();

        // Setup Endpoint
        let mut endpoint = Endpoint::new(devtype, uid);
        endpoint.set_evdev_params(evdev_info);

        // Register node
        mailbox.clone().register_node(endpoint.clone());

        Ok(EvdevDevice {
            mailbox,
            uid,
            endpoint,
            fd_path,
        })
    }

    /// Process evdev events
    /// NOTE: evdev doesn't necessarily group all event codes from a single Hid message into a
    /// single EV_SYN scan report. While annoying (and makes it hard to perfectly emulate hid) this
    /// is how normal NKRO keyboards are also handled on Linux so users won't notice a difference.
    /// On each scan report additional keys will be added to the HidIo packet so you'll eventually
    /// get the full set (just communication more "chatty"). This also complicates unit testing :/
    pub fn process(&mut self) -> std::io::Result<()> {
        let fd_path = self.fd_path.clone();

        // Initialize new evdev handle
        let file = std::fs::File::open(fd_path)?;
        let mut device = evdev_rs::Device::new_from_file(file)?;
        info!("Connection event uid:{} {}", self.uid, device_name(&device));

        // Take all event information (block events from other processes)
        device.grab(evdev_rs::GrabMode::Grab).unwrap();

        // Queue up evdev events to send
        // Each event is received individually, but we want all events that come from an
        // instance in time (in order to emulate how hid devices send devices; as well as how
        // HidIo packets send state)
        let mut pressed_keys = Vec::new();
        let mut event_queue: Vec<evdev_rs::InputEvent> = vec![];
        let mut event_queue_command = HidIoCommandId::HidKeyboard; // Default to a keyboard message
        let mut drop_until_next_syn_report = false;

        let mut event: std::io::Result<(evdev_rs::ReadStatus, evdev_rs::InputEvent)>;
        // Continuously scan for new events
        // This loop will block at next_event()
        loop {
            // TODO Implement ppoll (or similar) like on udev to handle timeout (to get the latency as low
            // as possible without pinning the cpu)
            // Currently we are just blocking and using a tokio blocking thread (also low latency)
            // However it's difficult to end this cleanly.
            event = device.next_event(evdev_rs::ReadFlag::NORMAL | evdev_rs::ReadFlag::BLOCKING);
            if event.is_ok() {
                let mut result = event.ok().unwrap();
                // TODO send event message through mailbox
                debug!(
                    "uid:{} {:?} {:?} {}",
                    self.uid,
                    result.1.event_type(),
                    result.1.event_code,
                    result.1.value
                );

                match result.0 {
                    evdev_rs::ReadStatus::Sync => {
                        // Dropped packet (this shouldn't happen)
                        // We should warn about it though
                        warn!("Dropped evdev event! - Attempting to resync...");
                        while result.0 == evdev_rs::ReadStatus::Sync {
                            warn!(
                                "Dropped: uid:{} {:?} {:?} {}",
                                self.uid,
                                result.1.event_type(),
                                result.1.event_code,
                                result.1.value
                            );
                            event = device.next_event(evdev_rs::ReadFlag::SYNC);
                            if event.is_ok() {
                                result = event.ok().unwrap();
                            } else {
                                return Ok(());
                            }
                        }
                        warn!("Resyncing successful.");
                    }
                    evdev_rs::ReadStatus::Success => {
                        match &result.1.event_code {
                            // Check if we've received an EV_SYN(SYN_REPORT) which indicates the event
                            // queue should be flushed
                            evdev_rs::enums::EventCode::EV_SYN(
                                evdev_rs::enums::EV_SYN::SYN_REPORT,
                            ) => {
                                if drop_until_next_syn_report {
                                    // Drop any queued events
                                    event_queue.clear();
                                    drop_until_next_syn_report = false;
                                } else {
                                    // - Send enqueued events -
                                    // Generate HidIo packet data
                                    let data = match event_queue_command {
                                        HidIoCommandId::HidKeyboard => {
                                            for event in event_queue.drain(..) {
                                                if let Ok((HidIoCommandId::HidKeyboard, usage)) =
                                                    evdev2basehid(event.event_code)
                                                {
                                                    update_pressed_keys(
                                                        &mut pressed_keys,
                                                        usage as u8,
                                                        event.value,
                                                    );
                                                }
                                            }
                                            pressed_keys.clone()
                                        }
                                        // TODO Currently ignoring other send events
                                        _ => {
                                            debug!(
                                                "Ignoring send: uid:{} {:?}",
                                                self.uid, event_queue
                                            );
                                            event_queue.clear();
                                            continue;
                                        }
                                    };

                                    // Encode the message as a HidIo packet
                                    self.mailbox
                                        .try_send_command(
                                            mailbox::Address::DeviceHid { uid: self.uid },
                                            mailbox::Address::All,
                                            event_queue_command,
                                            data,
                                            false,
                                        )
                                        .unwrap();
                                }
                                continue;
                            }
                            // Check if we've received an EV_SYN(SYN_DROPPED) which indicates all
                            // events until *after* the *next* EV_SYN(SYN_REPORT) should be dropped
                            evdev_rs::enums::EventCode::EV_SYN(
                                evdev_rs::enums::EV_SYN::SYN_DROPPED,
                            ) => {
                                drop_until_next_syn_report = true;
                                continue;
                            }
                            _ => {}
                        }

                        // Select the type of HidIo Packet being sent based off of the device type
                        event_queue_command = match self.endpoint.type_() {
                            common_capnp::NodeType::HidKeyboard => {
                                // Filter for keyboard events
                                if !&result.1.is_type(&evdev_rs::enums::EventType::EV_KEY) {
                                    continue;
                                }
                                HidIoCommandId::HidKeyboard
                            }
                            common_capnp::NodeType::HidMouse => {
                                // Filter for mouse events
                                // TODO
                                // TODO We may need to handle more complicated mouse packets
                                HidIoCommandId::HidMouse
                            }
                            common_capnp::NodeType::HidJoystick => {
                                // Filter for joystick events
                                // TODO
                                // TODO We may need to handle more complicated joystick packets
                                HidIoCommandId::HidJoystick
                            }
                            _ => {
                                panic!(
                                    "Unknown type for EvdevDevice endpoint node: {:?}",
                                    self.endpoint.type_()
                                );
                            }
                        };

                        // Enqueue event
                        event_queue.push(result.1);
                    }
                }
            } else {
                // Disconnection event, shutdown processing loop
                // This object should be deallocated as well
                let err = event.err().unwrap();
                match err.raw_os_error() {
                    Some(libc::EAGAIN) => continue,
                    _ => {
                        info!(
                            "Disconnection event uid:{} {}",
                            self.uid,
                            device_name(&device)
                        );
                        return Ok(());
                    }
                }
            }

            // TODO Check if there are more events, if yes, keep trying to enqueue
        }
    }
}

fn update_pressed_keys(keys: &mut Vec<u8>, usage: u8, value: i32) {
    match value {
        0 => keys.retain(|&key| key != usage),
        1 if !keys.contains(&usage) => keys.push(usage),
        _ => {}
    }
}

#[test]
fn maps_standard_media_and_sparse_keys_by_usage() {
    use evdev_rs::enums::{EventCode, EV_KEY};
    assert_eq!(
        evdev2basehid(EventCode::EV_KEY(EV_KEY::KEY_A)).unwrap(),
        (HidIoCommandId::HidKeyboard, 4)
    );
    assert_eq!(
        evdev2basehid(EventCode::EV_KEY(EV_KEY::KEY_CLEAR)).unwrap(),
        (HidIoCommandId::HidKeyboard, 0x9c)
    );
    assert_eq!(
        evdev2basehid(EventCode::EV_KEY(EV_KEY::KEY_PLAYPAUSE)).unwrap(),
        (HidIoCommandId::HidConsumerCtrl, 0xcd)
    );
    assert!(evdev2basehid(EventCode::EV_KEY(EV_KEY::KEY_OK)).is_err());
    assert!(evdev2basehid(EventCode::EV_KEY(EV_KEY::KEY_MAX)).is_err());
}

#[test]
fn keyboard_state_preserves_held_keys_and_ignores_repeat() {
    let mut keys = Vec::new();
    update_pressed_keys(&mut keys, 4, 1);
    update_pressed_keys(&mut keys, 5, 1);
    update_pressed_keys(&mut keys, 4, 1);
    update_pressed_keys(&mut keys, 5, 2);
    assert_eq!(keys, [4, 5]);
    update_pressed_keys(&mut keys, 4, 0);
    update_pressed_keys(&mut keys, 6, 0);
    assert_eq!(keys, [5]);
    update_pressed_keys(&mut keys, 5, 0);
    assert!(keys.is_empty());
}

impl Drop for EvdevDevice {
    fn drop(&mut self) {
        // Unregister node
        self.mailbox.unregister_node(self.uid);
    }
}

/// Build a unique device name string
fn device_name(device: &evdev_rs::Device) -> String {
    let string = format!(
        "[{:04x}:{:04x}-{:?}] {} {} {}",
        device.vendor_id(),
        device.product_id(),
        evdev_rs::enums::int_to_bus_type(device.bustype() as u32),
        device.name().unwrap_or(""),
        device.phys().unwrap_or(""),
        device.uniq().unwrap_or(""),
    );
    string
}

// From evdev types, determine what type of hid-io device this is
// Scanned in order of Keyboard, Mouse then Joystick
// Keyboard
// - Has one of two homing keys
// Mouse
// - Has the left mouse button
// Joystick
// - Has a trigger button
fn device_type(
    device: &evdev_rs::Device,
    fd_path: String,
) -> std::io::Result<common_capnp::NodeType> {
    use evdev_rs::enums::*;

    if device.has(&EventCode::EV_KEY(EV_KEY::KEY_F))
        || device.has(&EventCode::EV_KEY(EV_KEY::KEY_J))
    {
        Ok(common_capnp::NodeType::HidKeyboard)
    } else if device.has(&EventCode::EV_KEY(EV_KEY::BTN_LEFT)) {
        Ok(common_capnp::NodeType::HidMouse)
    } else if device.has(&EventCode::EV_KEY(EV_KEY::BTN_TRIGGER)) {
        Ok(common_capnp::NodeType::HidJoystick)
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{fd_path} is not a keyboard, mouse or joystick"),
        ))
    }
}

// evdev processing
//
// TODO
// udev to wait on new evdev devices
// udev to scan for already attached devices
// Allocate uid per unique device
// Have list of evdev devices to query
// Handle removal and re-insertion with same uid
// Use async to wait for evdev events (block on next event, using spawn_blocking)
// Send mailbox message with necessary info (API will handle re-routing message)

// hidapi processing
//
// This thread periodically refreshes the USB device list to see if a new device needs to be attached
// The thread also handles reading/writing from connected interfaces
//
// XXX (HaaTa) hidapi is not thread-safe on all platforms, so don't try to create a thread per device
/*
async fn processing(mut mailbox: mailbox::Mailbox) {
    info!("Spawning hidapi spawning thread...");

    // Initialize Hid interface
    let mut api = ::hidapi::HidApi::new().expect("Hid API object creation failed");

    let mut devices: Vec<HidIoController> = vec![];

    let mut last_scan = Instant::now();
    let mut enumerate = true;

    // Loop infinitely, the watcher only exits if the daemon is quit
    loop {
        while enumerate {
            if !RUNNING.load(Ordering::SeqCst) {
                return;
            }

            // Refresh devices list
            api.refresh_devices().unwrap();

            // Iterate over found USB interfaces and select usable ones
            debug!("Scanning for devices");
            for device_info in api.device_list() {
                let device_str = format!(
                    "Device: {:#?}\n    {} R:{}",
                    device_info.path(),
                    device_name(device_info),
                    device_info.release_number()
                );
                debug!("{}", device_str);

                // Use usage page and usage for matching  compatible device
                if !match_device(device_info) {
                    continue;
                }

                // Build set of Hid info to make unique comparisons
                let mut info = HidApiInfo::new(device_info);

                // Determine if id can be reused
                // Criteria
                // 1. Must match (even if field isn't valid)
                //    vid, pid, usage page, usage, manufacturer, product, serial, interface
                // 2. Must not currently be in use (generally, use path to differentiate)
                let key = info.build_hidapi_key();
                let uid = match mailbox.get_uid(key.clone(), format!("{:#?}", device_info.path())) {
                    Some(0) => {
                        // Device has already been registered
                        continue;
                    }
                    Some(uid) => uid,
                    None => {
                        // Get last created id and increment
                        (*mailbox.last_uid.write().unwrap()) += 1;
                        let uid = *mailbox.last_uid.read().unwrap();

                        // Add id to lookup
                        mailbox.add_uid(key, uid);
                        uid
                    }
                };

                // Check to see if already connected
                if devices.iter().any(|dev| dev.uid == uid) {
                    continue;
                }

                // Add device
                info!("Connecting to uid:{} {}", uid, device_str);

                // If serial number is a MAC address, this is a bluetooth device
                lazy_static! {
                    static ref RE: Regex =
                        Regex::new(r"([0-9a-fA-F][0-9a-fA-F]:){5}([0-9a-fA-F][0-9a-fA-F])")
                            .unwrap();
                }
                let is_ble = RE.is_match(match device_info.serial_number() {
                    Some(s) => s,
                    _ => "",
                });

                // Create node
                let mut node = Endpoint::new(
                    if is_ble {
                        NodeType::BleKeyboard
                    } else {
                        NodeType::UsbKeyboard
                    },
                    uid,
                );
                node.set_hidapi_params(info);

                // Connect to device
                debug!("Attempt to open {:#?}", node);
                match api.open_path(device_info.path()) {
                    Ok(device) => {
                        println!("Connected to {}", node);
                        let device = HidApiDevice::new(device);
                        let mut device =
                            HidIoEndpoint::new(Box::new(device), USB_FULLSPEED_PACKET_SIZE as u32);

                        if let Err(e) = device.send_sync() {
                            // Could not open device (likely removed, or in use)
                            warn!("Processing - {}", e);
                            continue;
                        }

                        // Setup device controller (handles communication and protocol conversion
                        // for the HidIo device)
                        let master = HidIoController::new(mailbox.clone(), uid, device);
                        devices.push(master);

                        // Add device to node list
                        mailbox.nodes.write().unwrap().push(node);
                    }
                    Err(e) => {
                        // Could not open device (likely removed, or in use)
                        warn!("Processing - {}", e);
                        continue;
                    }
                };
            }

            // Update scan time
            last_scan = Instant::now();

            if !devices.is_empty() {
                debug!("Enumeration finished");
                enumerate = false;
            } else {
                // Sleep so we don't starve the CPU
                // TODO (HaaTa) - There should be a better way to watch the ports, but still be responsive
                // XXX - Rewrite hidapi with rust and include async
                tokio::time::sleep(std::time::Duration::from_millis(ENUMERATE_DELAY)).await;
            }
        }

        loop {
            if !RUNNING.load(Ordering::SeqCst) {
                return;
            }

            if devices.is_empty() {
                info!("No connected devices. Forcing scan");
                enumerate = true;
                break;
            }

            // TODO (HaaTa): Make command-line argument/config option
            if last_scan.elapsed().as_millis() >= 1000 {
                enumerate = true;
                break;
            }

            // Process devices
            let mut removed_devices = vec![];
            let mut io_events: usize = 0;
            devices = devices
                .drain_filter(|dev| {
                    // Check if disconnected
                    let ret = dev.process();
                    let result = ret.is_ok();
                    if ret.is_err() {
                        removed_devices.push(dev.uid);
                        info!("{} disconnected. No longer polling it", dev.uid);
                    } else {
                        // Record io events (used to schedule sleeps)
                        io_events += ret.ok().unwrap();
                    }
                    result
                })
                .collect::<Vec<_>>();

            // Modify nodes list to remove any uids that were disconnected
            // uids are unique across both api and devices, so this is always safe to do
            if !removed_devices.is_empty() {
                let new_nodes = mailbox
                    .nodes
                    .read()
                    .unwrap()
                    .clone()
                    .drain_filter(|node| !removed_devices.contains(&node.uid()))
                    .collect::<Vec<_>>();
                *mailbox.nodes.write().unwrap() = new_nodes;
            }

            // If there was any IO, on any of the devices, do not sleep, only sleep when all devices are idle
            if io_events == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(POLL_DELAY)).await;
            }
        }
    }
}
*/

/// Supported Ids by this module
pub fn supported_ids() -> Vec<HidIoCommandId> {
    let ids: Vec<HidIoCommandId> = vec![];
    ids
}

/// evdev initialization
///
/// Sets up processing threads for udev and evdev.
pub async fn initialize(_mailbox: mailbox::Mailbox) {
    info!("Initializing device/evdev...");

    // Spawn watcher thread (tokio)
    // TODO - udev monitoring (waiting for devices to reconnect)
    // TODO - evev monitoring (monitoring is done by api request, grabbing is an option)
    /*
    let local = tokio::task::LocalSet::new();
    local.run_until(processing(mailbox)).await;
    */
}

/// Finds an input event device handle using udev
pub fn udev_find_input_event_device(
    vid: u16,
    pid: u16,
    subsystem: String,
    uniq: String,
    timeout: std::time::Duration,
) -> Result<udev::Device, std::io::Error> {
    let start = std::time::Instant::now();
    let parent = vhid::uhid::udev_find_device(vid, pid, subsystem, uniq, timeout)?;
    if parent.devnode().is_some() && parent.sysname().to_string_lossy().starts_with("event") {
        return Ok(parent);
    }

    loop {
        let mut enumerator = udev::Enumerator::new()?;
        enumerator.match_parent(&parent)?;
        enumerator.match_subsystem("input")?;
        if let Some(device) = enumerator.scan_devices()?.find(|device| {
            device.devnode().is_some() && device.sysname().to_string_lossy().starts_with("event")
        }) {
            return Ok(device);
        }
        let remaining = timeout.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "Could not find input event device",
            ));
        }
        std::thread::sleep(remaining.min(std::time::Duration::from_millis(20)));
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::logging::setup_logging_lite;
    use std::sync::{Arc, RwLock};

    #[test]
    #[ignore]
    fn uhid_evdev_keyboard_test() {
        setup_logging_lite().ok();
        // Create uhid keyboard interface
        let name = "evdev-keyboard-nkro-test".to_string();
        let mailbox = mailbox::Mailbox {
            ..Default::default()
        };

        // Adjust next uid to make it easier to debug parallel tests
        *mailbox.last_uid.write().unwrap() = 10;

        // Generate a unique key (to handle parallel tests)
        let uniq = nanoid::nanoid!();

        // Instantiate hid device
        let mut keyboard = vhid::uhid::KeyboardNkro::new(
            mailbox.clone(),
            name,
            "".to_string(),
            uniq.clone(),
            uhid_virt::Bus::USB,
            vhid::IC_VID as u32,
            vhid::IC_PID_KEYBOARD as u32,
            0,
            0,
        )
        .unwrap();

        // Make sure device is there (will poll for a while just in case uhid/kernel is slow)
        let device = match udev_find_input_event_device(
            vhid::IC_VID,
            vhid::IC_PID_KEYBOARD,
            "input".to_string(),
            uniq,
            std::time::Duration::new(10, 0),
        ) {
            Ok(device) => device,
            Err(err) => {
                panic!("Could not find udev device... {}", err);
            }
        };

        let fd_path = device.devnode().unwrap().to_str().unwrap().to_owned();

        // Now that both uhid and evdev nodes are setup we can attempt to send some keypresses to
        // validate that evdev is working correctly
        // However, before we can send any keypresses, a mailbox receiver is setup to watch for the incoming
        // messages
        let mut receiver = mailbox.sender.subscribe(); // Subscribe to mailbox messages

        let rt = tokio::runtime::Runtime::new().unwrap();
        let status: Arc<RwLock<bool>> = Arc::new(RwLock::new(false));
        let status2 = status.clone();

        // Start listening for mailbox messages
        rt.spawn(async move {
            // These are the expected messages
            // Due to how evdev works, it's possible that at least one additional empty packet will be
            // sent. Just ignore any extra packets.
            let expected_msgs = vec![vec![4], vec![4, 5], vec![5], vec![]];
            let mut msg_pos = 0;

            loop {
                match receiver.recv().await {
                    Ok(msg) => {
                        // Keep listening for extra messages after completing the verification
                        if msg_pos == expected_msgs.len() {
                            assert!(msg.data.data.is_empty(), "Unexpected message: {msg:?}");
                            continue;
                        }

                        // Verify the incoming keypresses
                        if msg.data.data.to_vec() == expected_msgs[msg_pos] {
                            msg_pos += 1;
                            if msg_pos == expected_msgs.len() {
                                *status.write().unwrap() = true;
                            }
                        } else {
                            assert!(
                                msg.data.data.to_vec() == vec![],
                                "Unexpected message: {:?}",
                                msg
                            );
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        panic!("Mailbox has been closed unexpectedly!");
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                        panic!(
                            "Mailbox has received too many messages, lagging by: {}",
                            skipped
                        );
                    }
                };
            }
        });

        // Start listening for evdev events
        rt.spawn(async move {
            tokio::task::spawn_blocking(move || {
                EvdevDevice::new(mailbox.clone(), fd_path)
                    .unwrap()
                    .process()
                    .unwrap();
            });
        });

        rt.block_on(async {
            // Make sure everything is initialized and monitoring
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;

            // Send A;A,B;B key using uhid device
            // TODO integrate layouts-rs from  (to have symbolic testing inputs)
            keyboard.send(vec![4]).unwrap();
            keyboard.send(vec![4, 5]).unwrap();
            keyboard.send(vec![5]).unwrap();
            keyboard.send(vec![]).unwrap();

            // Give some time for the events to propagate
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        });

        // Force the runtime to shutdown
        rt.shutdown_timeout(std::time::Duration::from_millis(100));
        let status: bool = *status2.read().unwrap();
        assert!(status, "Test failed");
    }
}
