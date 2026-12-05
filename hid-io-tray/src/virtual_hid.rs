//! Linux virtual USB HID transport. The kernel owns input event translation.

use hidapi::HidApi;
use std::{
    fs::File,
    io,
    sync::atomic::{AtomicBool, Ordering},
};
use uhid_virt::{Bus, CreateParams, UHIDDevice};

const KEYBOARD: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x15, 0, 0x25, 1, 0x75,
    1, 0x95, 8, 0x81, 2, 0x75, 8, 0x95, 1, 0x81, 3, 0x19, 0, 0x29, 0xff, 0x26, 0xff, 0, 0x75, 8,
    0x95, 6, 0x81, 0, 0xc0,
];
const MOUSE: &[u8] = &[
    0x05, 1, 0x09, 2, 0xa1, 1, 0x09, 1, 0xa1, 0, 0x05, 9, 0x19, 1, 0x29, 8, 0x15, 0, 0x25, 1, 0x75,
    1, 0x95, 8, 0x81, 2, 0x05, 1, 0x09, 0x30, 0x09, 0x31, 0x09, 0x38, 0x15, 0x81, 0x25, 0x7f, 0x75,
    8, 0x95, 3, 0x81, 6, 0xc0, 0xc0,
];
const JOYSTICK: &[u8] = &[
    0x05, 1, 0x09, 4, 0xa1, 1, 0x09, 0x30, 0x09, 0x31, 0x09, 0x32, 0x09, 0x35, 0x16, 1, 0x80, 0x26,
    0xff, 0x7f, 0x75, 16, 0x95, 4, 0x81, 2, 0x05, 9, 0x19, 1, 0x29, 16, 0x15, 0, 0x25, 1, 0x75, 1,
    0x95, 16, 0x81, 2, 0xc0,
];

fn create(name: &str, product: u32, descriptor: &[u8]) -> io::Result<UHIDDevice<File>> {
    UHIDDevice::create(parameters(name, product, descriptor))
}

fn parameters(name: &str, product: u32, descriptor: &[u8]) -> CreateParams {
    CreateParams {
        name: format!("HID-IO Virtual {name}"),
        phys: format!("hid-io-tray/{name}"),
        uniq: String::new(),
        bus: Bus::USB,
        vendor: 0x308f,
        product,
        version: 1,
        country: 0,
        rd_data: descriptor.to_vec(),
    }
}

fn parse_input(report: &[u8]) -> Option<(u16, &[u8])> {
    let id = u16::from_le_bytes(report.get(2..4)?.try_into().ok()?);
    let data = crate::payload(report, 5, id).ok()?;
    let expected = match id {
        0x40 => 8,
        0x42 => 4,
        0x43 => 10,
        _ => return None,
    };
    if data.len() != expected {
        return None;
    }
    Some((id, data))
}

fn single_device<T>(mut devices: impl Iterator<Item = T>) -> Result<T, &'static str> {
    let info = devices.next().ok_or("HID-IO interface is absent")?;
    if devices.next().is_some() {
        return Err("Connect one HID-IO device for the virtual relay");
    }
    Ok(info)
}

/// Relay only the HID-IO HID-IO interface and only while explicitly enabled.
/// Endpoint handles are held open and the hot path does one HID read and one
/// UHID write. Dropping the fds removes the input devices and held keys.
pub fn relay(stop: &AtomicBool) -> Result<(), Box<dyn std::error::Error>> {
    let api = HidApi::new()?;
    let devices = api
        .device_list()
        .filter(|info| info.usage_page() == crate::USAGE_PAGE && info.usage() == crate::USAGE);
    let info = single_device(devices)?;
    let hid = info.open_device(&api)?;
    let mut keyboard = create("Keyboard", 0x0030, KEYBOARD)?;
    let mut mouse = create("Mouse", 0x0031, MOUSE)?;
    let mut joystick = create("Joystick", 0x0032, JOYSTICK)?;
    pump(
        stop,
        |packet| Ok(hid.read_timeout(packet, 100)?),
        |id, data| {
            match id {
                0x40 => keyboard.write(data)?,
                0x42 => mouse.write(data)?,
                0x43 => joystick.write(data)?,
                _ => unreachable!(),
            };
            Ok(())
        },
    )
}

fn pump(
    stop: &AtomicBool,
    mut read: impl FnMut(&mut [u8; 64]) -> Result<usize, Box<dyn std::error::Error>>,
    mut write: impl FnMut(u16, &[u8]) -> io::Result<()>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut packet = [0; 64];
    while !stop.load(Ordering::Relaxed) {
        let count = read(&mut packet)?;
        if let Some((id, data)) = parse_input(&packet[..count]) {
            write(id, data)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_descriptors_and_single_device_selection() {
        for (name, id, descriptor, usage) in [
            ("Keyboard", 0x30, KEYBOARD, 6),
            ("Mouse", 0x31, MOUSE, 2),
            ("Joystick", 0x32, JOYSTICK, 4),
        ] {
            let config = parameters(name, id, descriptor);
            assert_eq!(config.name, format!("HID-IO Virtual {name}"));
            assert_eq!(
                (config.vendor, config.product, config.bus),
                (0x308f, id, Bus::USB)
            );
            assert_eq!(&config.rd_data[..4], &[5, 1, 9, usage]);
        }
        assert!(single_device(std::iter::empty::<u8>()).is_err());
        assert_eq!(single_device([7].into_iter()), Ok(7));
        assert!(single_device([7, 8].into_iter()).is_err());
    }

    #[test]
    fn relay_dispatches_devices_and_exits_on_stop() {
        let stop = AtomicBool::new(false);
        let mut frames = [(0x40, 8), (0xff, 1), (0x42, 4), (0x43, 10)].into_iter();
        let mut written = Vec::new();
        pump(
            &stop,
            |buf| {
                let (id, size) = frames.next().unwrap();
                buf[..4].copy_from_slice(&[0xa0, size as u8 + 2, id, 0]);
                Ok(size + 4)
            },
            |id, data| {
                written.push((id, data.len()));
                if id == 0x43 {
                    stop.store(true, Ordering::Relaxed);
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(written, [(0x40, 8), (0x42, 4), (0x43, 10)]);
        stop.store(false, Ordering::Relaxed);
        assert!(pump(&stop, |_| Err("unplugged".into()), |_, _| unreachable!()).is_err());
    }

    #[test]
    fn accepts_only_complete_supported_input_shapes() {
        for (id, size) in [(0x40, 8), (0x42, 4), (0x43, 10)] {
            let mut packet = [0; 64];
            packet[..4].copy_from_slice(&[0xa0, size as u8 + 2, id, 0]);
            assert_eq!(
                parse_input(&packet),
                Some((id.into(), &packet[4..4 + size]))
            );
            assert!(parse_input(&packet[..4 + size - 1]).is_none());
            packet[0] = 0;
            assert!(parse_input(&packet).is_none());
        }
    }
}
