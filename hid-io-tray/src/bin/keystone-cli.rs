//! Cross-platform Keystone HID-IO command-line tool (supports live USB HID-IO and `--simulate`).

use hid_io_tray::keystone::{
    verify_signed_update_for_device, BoardVariant, HidApiTransport, KeystoneClient,
    KeystoneTransport, SimulatedTransport,
};
use std::env;
use std::error::Error;
use std::fs;
use std::process;

fn usage() -> ! {
    eprintln!(
        "Usage: keystone-cli [--simulate [fullsize|tkl]] <command> [args...]\n\
         Commands:\n\
           enumerate\n\
           capabilities\n\
           health\n\
           recalibrate [scancode]\n\
           settings-read\n\
           settings-set <press> <release> [--commit]\n\
           audio-set <muted:0|1> <volume:0..255> <preset:0..4>\n\
           audio-preview <preset:1..4>\n\
           monitor <scancode...> [frames]\n\
           dfu-verify <signed-image.bin>\n\
           dfu-enter"
    );
    process::exit(2);
}

fn run_with_client<T: KeystoneTransport>(
    mut client: KeystoneClient<T>,
    args: &[String],
) -> Result<(), Box<dyn Error>> {
    let cmd = args.first().map(String::as_str).unwrap_or("");
    match cmd {
        "capabilities" => {
            let c = client.capabilities()?;
            println!("{c:#?}");
        }
        "health" => {
            let h = client.health()?;
            println!("{h:#?}");
        }
        "recalibrate" => {
            let sw = args.get(1).map(|s| s.parse::<u16>()).transpose()?;
            client.recalibrate(sw)?;
            println!("Recalibration triggered ({sw:?})");
        }
        "settings-read" => {
            let s = client.read_settings()?;
            println!("{s:#?}");
        }
        "settings-set" => {
            if args.len() < 3 {
                usage();
            }
            let press: u16 = args[1].parse()?;
            let release: u16 = args[2].parse()?;
            let commit = args.iter().any(|a| a == "--commit");
            client.stage_default_thresholds(press, release)?;
            if commit {
                let generation = client.commit()?;
                println!("Committed thresholds press={press} release={release} (gen={generation}, state={:?})", client.persistence);
            } else {
                client.apply()?;
                println!("Applied volatile thresholds press={press} release={release} (state={:?})", client.persistence);
            }
        }
        "audio-set" => {
            if args.len() < 4 {
                usage();
            }
            let muted = args[1] != "0";
            let vol: u8 = args[2].parse()?;
            let preset: u8 = args[3].parse()?;
            client.set_audio(muted, vol, preset)?;
            println!("Audio updated: muted={muted} volume={vol} preset={preset}");
        }
        "audio-preview" => {
            if args.len() < 2 {
                usage();
            }
            let preset: u8 = args[1].parse()?;
            client.preview_audio(preset)?;
            println!("Triggered audio preview for preset {preset}");
        }
        "monitor" => {
            if args.len() < 2 {
                usage();
            }
            let keys: Vec<u16> = args[1..]
                .iter()
                .filter_map(|s| s.parse::<u16>().ok())
                .take(12)
                .collect();
            let epoch = client.subscribe_telemetry(&keys)?;
            println!("Subscribed to {keys:?} (epoch={epoch})");
            for _ in 0..5 {
                if let Some(frame) = client.transport.read_telemetry(200)? {
                    println!(
                        "seq={} ts={}ms flags={} drops={} keys={:?}",
                        frame.seq, frame.device_time_ms, frame.flags, frame.drops, frame.keys
                    );
                }
            }
            client.subscribe_telemetry(&[])?;
        }
        "dfu-verify" => {
            if args.len() < 2 {
                usage();
            }
            let caps = client.capabilities()?;
            let bytes = fs::read(&args[1])?;
            let info = verify_signed_update_for_device(&bytes, caps.variant)?;
            println!(
                "VERIFIED signed update for {}: target={:#010x} version={} addr={:#010x} len={}B",
                caps.variant.label(),
                info.target,
                info.version,
                info.address,
                info.payload_len
            );
        }
        "dfu-enter" => {
            client.enter_dfu()?;
            println!("Entered Keystone bootloader DFU mode");
        }
        _ => usage(),
    }
    Ok(())
}

fn main() {
    let raw: Vec<String> = env::args().skip(1).collect();
    if raw.is_empty() {
        usage();
    }
    let (simulate, variant, rest) = if raw[0] == "--simulate" {
        if raw.get(1).map(String::as_str) == Some("tkl") {
            (true, BoardVariant::Tkl, &raw[2..])
        } else if raw.get(1).map(String::as_str) == Some("fullsize") {
            (true, BoardVariant::Fullsize, &raw[2..])
        } else {
            (true, BoardVariant::Fullsize, &raw[1..])
        }
    } else {
        (false, BoardVariant::Fullsize, &raw[..])
    };

    if rest.first().map(String::as_str) == Some("enumerate") {
        if simulate {
            println!("Simulated: {} (HID-IO 0xFF1C/0x1100)", variant.label());
        } else {
            for label in hid_io_tray::labels(hid_io_tray::scan(false)) {
                println!("{label}");
            }
        }
        return;
    }

    let result = if simulate {
        run_with_client(KeystoneClient::new(SimulatedTransport::new(variant)), rest)
    } else {
        match HidApiTransport::open_first() {
            Ok((_name, transport)) => run_with_client(KeystoneClient::new(transport), rest),
            Err(err) => Err(err),
        }
    };
    if let Err(err) = result {
        eprintln!("Error: {err}");
        process::exit(1);
    }
}
