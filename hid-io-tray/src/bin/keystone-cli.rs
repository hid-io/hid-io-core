//! Cross-platform Keystone HID-IO command-line tool (supports live USB HID-IO and `--simulate`).

use hid_io_tray::keystone::{
    AnalogGamepadMapper, AudioStreamFormat, BoardVariant, GamepadConfig, HidApiTransport,
    KeystoneClient, KeystoneProfile, KeystoneTransport, SimulatedTransport, decode_wav_to_u8_pcm,
    generate_chime_pcm, verify_signed_update_for_device,
};
use std::collections::BTreeMap;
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
           profile-export <file.json>\n\
           profile-import <file.json> [--commit]\n\
           audio-set <muted:0|1> <volume:0..255> <preset:0..4>\n\
           audio-preview <preset:1..4>\n\
           audio-stream <chime|file.wav> [gain:0..255]\n\
           monitor <scancode...> [frames]\n\
           gamepad-demo [frames]\n\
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
                println!(
                    "Committed thresholds press={press} release={release} (gen={generation}, state={:?})",
                    client.persistence
                );
            } else {
                client.apply()?;
                println!(
                    "Applied volatile thresholds press={press} release={release} (state={:?})",
                    client.persistence
                );
            }
        }
        "profile-export" => {
            if args.len() < 2 {
                usage();
            }
            let s = client.read_settings()?;
            let prof = KeystoneProfile {
                name: "Exported".into(),
                app_match: None,
                default_press: s.default_press,
                default_release: s.default_release,
                key_overrides: BTreeMap::new(),
                audio_muted: s.audio_muted,
                audio_preset: s.audio_preset,
            };
            fs::write(&args[1], prof.to_json())?;
            println!("Exported Keystone profile to {}", args[1]);
        }
        "profile-import" => {
            if args.len() < 2 {
                usage();
            }
            let raw = fs::read_to_string(&args[1])?;
            let prof = KeystoneProfile::from_json(&raw)?;
            let commit = args.iter().any(|a| a == "--commit");
            client.stage_default_thresholds(prof.default_press, prof.default_release)?;
            for (&sw, &(p, r)) in &prof.key_overrides {
                client.stage_key_override(sw, p, r)?;
            }
            client.set_audio(prof.audio_muted, 64, prof.audio_preset)?;
            if commit {
                let generation = client.commit()?;
                println!(
                    "Imported and committed profile '{}' (gen={generation})",
                    prof.name
                );
            } else {
                client.apply()?;
                println!("Imported and applied volatile profile '{}'", prof.name);
            }
        }
        "gamepad-demo" => {
            let frames: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(5);
            let cfg = GamepadConfig::default();
            let mapper = AnalogGamepadMapper { config: cfg };
            let sub_keys = [
                cfg.left_x_neg,
                cfg.left_x_pos,
                cfg.left_y_neg,
                cfg.left_y_pos,
                cfg.throttle_pos,
                cfg.brake_pos,
            ];
            let epoch = client.subscribe_telemetry(&sub_keys)?;
            println!("Analog gamepad stream active (epoch={epoch}, keys={sub_keys:?})");
            for _ in 0..frames {
                if let Some(frame) = client.transport.read_telemetry(200)? {
                    let map: BTreeMap<u16, u16> = frame.keys.into_iter().collect();
                    let rep = mapper.map_frame(&map, 0);
                    println!("gamepad report={rep:02x?}");
                }
            }
            let neutral = AnalogGamepadMapper::neutral_report();
            println!("neutralized on exit={neutral:02x?}");
            let _ = client.subscribe_telemetry(&[]);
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
        "audio-stream" => {
            if args.len() < 2 {
                usage();
            }
            let gain: u8 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(200);
            let (rate, pcm) = if args[1] == "chime" {
                (11_025u16, generate_chime_pcm())
            } else {
                let raw = fs::read(&args[1])?;
                decode_wav_to_u8_pcm(&raw)?
            };
            let sent = client.stream_pcm_clip(rate, AudioStreamFormat::PcmU8, gain, &pcm)?;
            println!("Streamed {sent} PCM bytes at {rate} Hz (gain={gain}) over HID-IO");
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

#[cfg(test)]
mod tests {
    use super::*;
    use hid_io_tray::keystone::TARGET_KEYSTONE_FS;

    fn run(variant: BoardVariant, args: &[&str]) -> Result<(), Box<dyn Error>> {
        let client = KeystoneClient::new(SimulatedTransport::new(variant));
        let owned: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
        run_with_client(client, &owned)
    }

    #[test]
    fn cli_exercises_all_simulated_commands() {
        run(BoardVariant::Fullsize, &["capabilities"]).unwrap();
        run(BoardVariant::Tkl, &["capabilities"]).unwrap();
        run(BoardVariant::Fullsize, &["health"]).unwrap();
        run(BoardVariant::Fullsize, &["recalibrate"]).unwrap();
        run(BoardVariant::Fullsize, &["recalibrate", "1"]).unwrap();
        run(BoardVariant::Fullsize, &["settings-read"]).unwrap();
        run(BoardVariant::Fullsize, &["settings-set", "1500", "1200"]).unwrap();
        run(
            BoardVariant::Fullsize,
            &["settings-set", "1500", "1200", "--commit"],
        )
        .unwrap();
        run(BoardVariant::Fullsize, &["audio-set", "0", "80", "2"]).unwrap();
        run(BoardVariant::Fullsize, &["audio-preview", "2"]).unwrap();
        run(BoardVariant::Fullsize, &["audio-stream", "chime", "180"]).unwrap();
        run(BoardVariant::Fullsize, &["monitor", "45", "65"]).unwrap();
        run(BoardVariant::Fullsize, &["gamepad-demo", "2"]).unwrap();
        run(BoardVariant::Fullsize, &["dfu-enter"]).unwrap();

        let tmp = env::temp_dir();
        let prof_path = tmp.join("keystone_cli_test_profile.json");
        let prof_str = prof_path.to_string_lossy().to_string();
        run(BoardVariant::Fullsize, &["profile-export", &prof_str]).unwrap();
        run(BoardVariant::Fullsize, &["profile-import", &prof_str]).unwrap();
        run(
            BoardVariant::Fullsize,
            &["profile-import", &prof_str, "--commit"],
        )
        .unwrap();
        let _ = fs::remove_file(&prof_path);

        let img_path = tmp.join("keystone_cli_test_signed.bin");
        let img_str = img_path.to_string_lossy().to_string();
        let mut img = vec![0u8; 120 + 16];
        img[0..8].copy_from_slice(b"KIIBLD01");
        img[8..12].copy_from_slice(&TARGET_KEYSTONE_FS.to_le_bytes());
        img[12..16].copy_from_slice(&2u32.to_le_bytes());
        img[16..20].copy_from_slice(&0x0040_4000u32.to_le_bytes());
        img[20..24].copy_from_slice(&16u32.to_le_bytes());
        fs::write(&img_path, &img).unwrap();
        run(BoardVariant::Fullsize, &["dfu-verify", &img_str]).unwrap();
        assert!(run(BoardVariant::Tkl, &["dfu-verify", &img_str]).is_err());
        let _ = fs::remove_file(&img_path);
    }
}
