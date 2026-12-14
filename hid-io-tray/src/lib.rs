//! Direct HID transport for HID-IO discovery and Keystone host control.

pub mod keystone;

use hidapi::HidApi;
use std::error::Error;

pub const USAGE_PAGE: u16 = 0xff1c;
pub const USAGE: u16 = 0x1100;
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, PartialEq, Eq)]
pub struct DeviceStatus {
    pub name: String,
    pub firmware: Option<String>,
    pub optical: Option<u16>,
}

pub(crate) fn request(id: u16, data: &[u8]) -> Result<[u8; 65]> {
    if data.len() > 60 {
        return Err("HID-IO command exceeds one report".into());
    }
    let mut report = [0; 65];
    report[2] = (data.len() + 2) as u8;
    report[3..5].copy_from_slice(&id.to_le_bytes());
    report[5..5 + data.len()].copy_from_slice(data);
    Ok(report)
}

pub(crate) fn payload(report: &[u8], kind: u8, id: u16) -> Result<&[u8]> {
    let [header, len, low, high, ..] = report else {
        return Err("HID-IO response is truncated".into());
    };
    if *header == 0x40 && u16::from_le_bytes([*low, *high]) == id {
        return Err(format!("HID-IO command {id:#06x} was rejected").into());
    }
    if header >> 5 != kind || header & 0x1f != 0 || u16::from_le_bytes([*low, *high]) != id {
        return Err("Unexpected HID-IO response".into());
    }
    let end = usize::from(*len) + 2;
    report
        .get(4..end)
        .filter(|_| end <= 64)
        .ok_or_else(|| "Invalid HID-IO payload length".into())
}

fn read(
    read_report: impl FnOnce(&mut [u8; 64]) -> Result<usize>,
    report: &mut [u8; 64],
) -> Result<usize> {
    let size = read_report(report)?;
    if size == 0 {
        return Err("HID-IO request timed out".into());
    }
    Ok(size)
}

fn exchange(
    write_report: &mut impl FnMut(&[u8]) -> Result<usize>,
    read_report: &mut impl FnMut(&mut [u8; 64]) -> Result<usize>,
    command: u16,
    data: &[u8],
) -> Result<Vec<u8>> {
    let request = request(command, data)?;
    if write_report(&request)? != request.len() {
        return Err("Short HID-IO write".into());
    }
    let mut report = [0; 64];
    let size = read(read_report, &mut report)?;
    Ok(payload(&report[..size], 1, command)?.to_vec())
}

fn inspect(
    mut status: DeviceStatus,
    optical: bool,
    mut write_report: impl FnMut(&[u8]) -> Result<usize>,
    mut read_report: impl FnMut(&mut [u8; 64]) -> Result<usize>,
) -> DeviceStatus {
    status.firmware = exchange(&mut write_report, &mut read_report, 1, &[9])
        .ok()
        .and_then(|data| {
            data.strip_prefix(&[9])
                .and_then(|data| String::from_utf8(data.to_vec()).ok())
        });
    if optical && exchange(&mut write_report, &mut read_report, 0x31, b"optical").is_ok() {
        let mut report = [0; 64];
        if let Ok(size) = read(read_report, &mut report) {
            status.optical = payload(&report[..size], 5, 0x34)
                .ok()
                .and_then(optical_value);
        }
    }
    status
}

fn optical_value(data: &[u8]) -> Option<u16> {
    let reading: u16 = std::str::from_utf8(data)
        .ok()?
        .trim()
        .strip_prefix("PA1=")?
        .parse()
        .ok()?;
    (reading <= 4095).then_some(reading)
}

pub fn scan(query_optical: bool) -> Result<Vec<DeviceStatus>> {
    let api = HidApi::new()?;
    Ok(api
        .device_list()
        .filter(|info| info.usage_page() == USAGE_PAGE && info.usage() == USAGE)
        .map(|info| {
            let name = info.product_string().unwrap_or("HID-IO device").to_owned();
            let status = DeviceStatus {
                name,
                firmware: None,
                optical: None,
            };
            let Ok(device) = info.open_device(&api) else {
                return status;
            };
            inspect(
                status,
                query_optical,
                |report| Ok(device.write(report)?),
                |report| Ok(device.read_timeout(report, 350)?),
            )
        })
        .collect())
}

pub fn labels(devices: Result<Vec<DeviceStatus>>) -> Vec<String> {
    match devices {
        Ok(devices) if devices.is_empty() => vec!["No HID-IO devices found".into()],
        Ok(devices) => devices
            .iter()
            .map(|status| {
                let mut label = status.name.clone();
                if let Some(firmware) = &status.firmware {
                    label.push_str(&format!(" · {firmware}"));
                } else {
                    label.push_str(" · No firmware reply");
                }
                if let Some(adc) = status.optical {
                    label.push_str(&format!(" · Optical {adc}"));
                }
                label
            })
            .collect(),
        Err(error) => vec![format!("HID-IO unavailable · {error}")],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn displays_unavailable_and_identified_devices() {
        assert_eq!(labels(Ok(Vec::new())), ["No HID-IO devices found"]);
        assert_eq!(
            labels(Err("permission denied".into())),
            ["HID-IO unavailable · permission denied"]
        );
        assert_eq!(
            labels(Ok(vec![
                DeviceStatus {
                    name: "Optical keyboard".into(),
                    firmware: Some("1.2".into()),
                    optical: Some(42)
                },
                DeviceStatus {
                    name: "Keyboard".into(),
                    firmware: None,
                    optical: None
                },
            ])),
            [
                "Optical keyboard · 1.2 · Optical 42",
                "Keyboard · No firmware reply"
            ]
        );
    }

    #[test]
    fn frames_hid_reports_and_validates_acknowledgments() {
        assert_eq!(
            &request(0x31, b"optical").unwrap()[..12],
            b"\0\0\x09\x31\0optical"
        );
        assert_eq!(payload(b"\x20\x03\x01\x00\x09", 1, 1).unwrap(), &[9]);
        for report in [
            b"".as_slice(),
            b"\x20\x01\x01\0",
            b"\x20\x06\x01\0",
            b"\x40\x02\x01\0",
        ] {
            assert!(payload(report, 1, 1).is_err());
        }
    }

    #[test]
    fn inspection_reads_firmware_and_optionally_queries_optical() {
        let initial = || DeviceStatus {
            name: "board".into(),
            firmware: None,
            optical: None,
        };
        for optical in [false, true] {
            let mut responses = [
                b"\x20\x06\x01\0\x09v12".as_slice(),
                b"\x20\x02\x31\0",
                b"\xa0\x0b\x34\0PA1=1234\n",
            ]
            .into_iter();
            let mut commands = Vec::new();
            let status = inspect(
                initial(),
                optical,
                |packet| {
                    commands.push(packet[3]);
                    Ok(packet.len())
                },
                |buf| {
                    let response = responses.next().unwrap();
                    buf[..response.len()].copy_from_slice(response);
                    Ok(response.len())
                },
            );
            assert_eq!(status.firmware.as_deref(), Some("v12"));
            assert_eq!(status.optical, optical.then_some(1234));
            assert_eq!(commands, if optical { vec![1, 0x31] } else { vec![1] });
        }
        assert_eq!(
            inspect(initial(), true, |_| Ok(0), |_| unreachable!()),
            initial()
        );
        assert_eq!(
            inspect(initial(), true, |p| Ok(p.len()), |_| Ok(0)),
            initial()
        );
        assert!(request(0, &[0; 61]).is_err());
    }

    #[test]
    fn optical_readings_are_typed_and_range_checked() {
        assert_eq!(optical_value(b"PA1=3760\n"), Some(3760));
        assert_eq!(optical_value(b"PA1=4096\n"), None);
        assert_eq!(optical_value(b"PA1 unavailable"), None);
    }
}

#[cfg(target_os = "linux")]
pub mod virtual_hid;
