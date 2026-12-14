#[cfg(any(target_os = "windows", target_os = "macos"))]
use std::time::Instant;
use std::{error::Error, sync::mpsc, time::Duration};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

struct App {
    scan: Option<mpsc::Receiver<Vec<String>>>,
    labels: Vec<String>,
    #[cfg(target_os = "linux")]
    relay: Option<(
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        mpsc::Receiver<String>,
    )>,
}

impl App {
    fn new() -> Self {
        Self {
            scan: None,
            labels: vec!["Checking HID-IO devices…".into()],
            #[cfg(target_os = "linux")]
            relay: None,
        }
    }

    fn refresh(&mut self, scan: impl FnOnce() -> Vec<String> + Send + 'static) {
        if self.scan.is_none() {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(scan());
            });
            self.scan = Some(rx);
        }
    }

    fn event(&mut self, id: &str) -> bool {
        match id {
            "quit" => return false,
            "refresh" => self.refresh(|| hid_io_tray::labels(hid_io_tray::scan(false))),
            "keystone_typing" => {
                self.refresh(
                    || match hid_io_tray::keystone::HidApiTransport::open_first() {
                        Ok((_, t)) => {
                            let mut c = hid_io_tray::keystone::KeystoneClient::new(t);
                            let _ = c
                                .stage_default_thresholds(1600, 1300)
                                .and_then(|_| c.apply());
                            vec!["Keystone profile: Typing (1600/1300 volatile)".into()]
                        }
                        Err(e) => vec![format!("Keystone unavailable · {e}")],
                    },
                )
            }
            "keystone_gaming" => {
                self.refresh(
                    || match hid_io_tray::keystone::HidApiTransport::open_first() {
                        Ok((_, t)) => {
                            let mut c = hid_io_tray::keystone::KeystoneClient::new(t);
                            let _ = c.stage_default_thresholds(600, 400).and_then(|_| c.apply());
                            vec!["Keystone profile: Gaming (600/400 volatile)".into()]
                        }
                        Err(e) => vec![format!("Keystone unavailable · {e}")],
                    },
                )
            }
            #[cfg(target_os = "linux")]
            "relay" => self.toggle_relay(hid_io_tray::virtual_hid::relay),
            _ => {}
        }
        true
    }

    fn collect(&mut self) -> bool {
        let mut changed = false;
        if let Some(scan) = &self.scan {
            match scan.try_recv() {
                Ok(labels) => {
                    self.labels = labels;
                    changed = true;
                    self.scan = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.scan = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        #[cfg(target_os = "linux")]
        if let Some((_, result)) = &self.relay
            && let Ok(status) = result.try_recv()
        {
            self.relay = None;
            self.labels
                .retain(|line| !line.starts_with("Virtual HID: "));
            self.labels.push(status);
            changed = true;
        }
        changed
    }

    #[cfg(target_os = "linux")]
    fn toggle_relay(
        &mut self,
        relay: impl FnOnce(&std::sync::atomic::AtomicBool) -> Result<()> + Send + 'static,
    ) {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        if let Some((stop, _)) = &self.relay {
            stop.store(true, Ordering::Relaxed);
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let status = match relay(&worker_stop) {
                Ok(()) => "Virtual HID: stopped".to_owned(),
                Err(error) => format!("Virtual HID: {error}"),
            };
            let _ = tx.send(status);
        });
        self.relay = Some((stop, rx));
    }

    fn relay_active(&self) -> bool {
        #[cfg(target_os = "linux")]
        return self.relay.is_some();
        #[cfg(not(target_os = "linux"))]
        false
    }
}

fn icon_rgba() -> Vec<u8> {
    // Two high-contrast contacts joined by a trace, drawn at the tray's native size.
    (0_i32..24)
        .flat_map(|y| {
            (0_i32..24).flat_map(move |x| {
                let node = (5..=8).contains(&y) && (5..=8).contains(&x)
                    || (15..=18).contains(&y) && (15..=18).contains(&x);
                let trace = (7..=17).contains(&x) && (x - y).abs() <= 1;
                if node || trace {
                    [42, 187, 212, 255]
                } else {
                    [0, 0, 0, 0]
                }
            })
        })
        .collect()
}

fn start() -> Result<(App, TrayIcon)> {
    let mut app = App::new();
    let tray = TrayIconBuilder::new()
        .with_tooltip("HID-IO")
        .with_icon(Icon::from_rgba(icon_rgba(), 24, 24)?)
        .with_menu(Box::new(menu(&app.labels, false)?))
        .build()?;
    app.event("refresh");
    Ok((app, tray))
}

fn tick(app: &mut App, tray: &TrayIcon) -> Result<bool> {
    let mut changed = false;
    while let Ok(event) = MenuEvent::receiver().try_recv() {
        if !app.event(event.id().as_ref()) {
            return Ok(false);
        }
        changed = true;
    }
    if app.collect() || changed {
        tray.set_menu(Some(Box::new(menu(&app.labels, app.relay_active())?)));
    }
    Ok(true)
}

fn menu(labels: &[String], _relay: bool) -> Result<Menu> {
    let menu = Menu::new();
    for label in labels {
        menu.append(&MenuItem::new(label, false, None))?;
    }
    menu.append(&MenuItem::with_id("refresh", "Refresh devices", true, None))?;
    menu.append(&MenuItem::with_id(
        "keystone_typing",
        "Keystone: Typing profile (1600/1300)",
        true,
        None,
    ))?;
    menu.append(&MenuItem::with_id(
        "keystone_gaming",
        "Keystone: Gaming profile (600/400)",
        true,
        None,
    ))?;
    #[cfg(target_os = "linux")]
    menu.append(&MenuItem::with_id(
        "relay",
        if _relay {
            "Stop virtual devices"
        } else {
            "Start virtual devices"
        },
        true,
        None,
    ))?;
    menu.append(&MenuItem::with_id("quit", "Quit HID-IO", true, None))?;
    Ok(menu)
}

#[cfg(target_os = "linux")]
fn tray() -> Result<()> {
    let (mut app, icon) = start()?;
    while tick(&mut app, &icon)? {
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn tray() -> Result<()> {
    use tao::{
        event::{Event, StartCause},
        event_loop::{ControlFlow, EventLoop},
    };
    let event_loop = EventLoop::new();
    let mut app = None;
    event_loop.run(move |event, _, control| {
        *control = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(100));
        if matches!(event, Event::NewEvents(StartCause::Init)) {
            match start() {
                Ok(instance) => app = Some(instance),
                Err(error) => {
                    eprintln!("{error}");
                    *control = ControlFlow::Exit;
                }
            }
        }
        if let Some((app, icon)) = app.as_mut() {
            match tick(app, icon) {
                Ok(true) => {}
                Ok(false) => *control = ControlFlow::Exit,
                Err(error) => {
                    eprintln!("{error}");
                    *control = ControlFlow::Exit;
                }
            }
        }
    })
}

#[cfg(feature = "qualification")]
mod qualification;

fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        None => tray(),
        #[cfg(feature = "qualification")]
        Some("--qualify") => qualification::run(),
        #[cfg(target_os = "linux")]
        Some("--relay") => {
            hid_io_tray::virtual_hid::relay(&std::sync::atomic::AtomicBool::new(false))
        }
        Some("--list" | "--optical") => {
            let query_optical = std::env::args().nth(1).as_deref() == Some("--optical");
            for label in hid_io_tray::labels(hid_io_tray::scan(query_optical)) {
                println!("{label}");
            }
            Ok(())
        }
        _ => Err("Usage: hid-io-tray [--list|--optical|--relay]".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_until(mut f: impl FnMut() -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !f() {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
    }

    #[test]
    fn refresh_updates_labels_and_coalesces_requests() {
        let mut app = App::new();
        let (tx, rx) = mpsc::channel();
        app.refresh(move || rx.recv().unwrap());
        app.refresh(|| panic!("scan already active"));
        assert!(!app.collect());
        tx.send(vec!["Keyboard".into()]).unwrap();
        wait_until(|| app.collect());
        assert_eq!(app.labels, ["Keyboard"]);
        let (tx, rx) = mpsc::channel();
        app.scan = Some(rx);
        drop(tx);
        assert!(!app.collect());
        assert!(app.scan.is_none());
        assert!(app.event("unknown"));
        assert!(!app.event("quit"));
        assert_eq!(icon_rgba().len(), 24 * 24 * 4);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn relay_menu_state_stops_the_worker_and_reports_errors() {
        use std::sync::atomic::Ordering;
        let mut app = App::new();
        app.toggle_relay(|stop| {
            wait_until(|| stop.load(Ordering::Relaxed));
            Ok(())
        });
        assert!(app.relay_active());
        app.toggle_relay(|_| panic!("stop must not start a second worker"));
        wait_until(|| app.collect());
        assert!(!app.relay_active());
        assert!(app.labels.iter().any(|line| line == "Virtual HID: stopped"));
        app.toggle_relay(|_| Err("unplugged".into()));
        wait_until(|| app.collect());
        assert!(
            app.labels
                .iter()
                .any(|line| line == "Virtual HID: unplugged")
        );
        assert!(!app.labels.iter().any(|line| line == "Virtual HID: stopped"));
    }
}
