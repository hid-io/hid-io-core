//! Run a real tray backend on the platform's main thread.

use std::time::{Duration, Instant};

use super::{App, Result, menu, start, tick};

fn verify_menu(app: &App) -> Result<()> {
    let menu = menu(&app.labels, app.relay_active())?;
    let items = menu.items();
    let ids: Vec<&str> = items.iter().map(|item| item.id().as_ref()).collect();
    let actions = if cfg!(target_os = "linux") {
        &[
            "refresh",
            "keystone_typing",
            "keystone_gaming",
            "relay",
            "quit",
        ][..]
    } else {
        &["refresh", "keystone_typing", "keystone_gaming", "quit"][..]
    };
    if items.len() != app.labels.len() + actions.len() || !ids.ends_with(actions) {
        return Err(format!("Unexpected native menu layout: {ids:?}").into());
    }
    Ok(())
}

fn step(app: &mut App, icon: &tray_icon::TrayIcon, refreshed: &mut bool) -> Result<bool> {
    if !tick(app, icon)? {
        return Err("Tray quit before qualification finished".into());
    }
    if app.scan.is_some() {
        return Ok(false);
    }
    if app.labels.is_empty() || app.labels == ["Checking HID-IO devices…"] {
        return Err("HID discovery did not update the menu".into());
    }
    verify_menu(app)?;
    if !*refreshed {
        *refreshed = true;
        if !app.event("refresh") || app.scan.is_none() {
            return Err("Refresh did not schedule discovery".into());
        }
        return Ok(false);
    }
    if app.event("quit") {
        return Err("Quit did not request shutdown".into());
    }
    Ok(true)
}

#[cfg(target_os = "linux")]
pub fn run() -> Result<()> {
    let (mut app, icon) = start()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut refreshed = false;
    loop {
        if step(&mut app, &icon, &mut refreshed)? {
            drop(icon);
            println!("Tray qualification passed on Linux");
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("Tray qualification timed out".into());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn run() -> Result<()> {
    use tao::{
        event::{Event, StartCause},
        event_loop::{ControlFlow, EventLoop},
        platform::run_return::EventLoopExtRunReturn,
    };

    let mut loop_ = EventLoop::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut app = None;
    let mut refreshed = false;
    let mut result: Result<()> =
        Err("Native event loop exited before qualification completed".into());
    loop_.run_return(|event, _, control| {
        *control = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(25));
        let progress: Result<bool> = (|| {
            if matches!(event, Event::NewEvents(StartCause::Init)) {
                app = Some(start()?);
            }
            if let Some((app, icon)) = app.as_mut()
                && step(app, icon, &mut refreshed)?
            {
                return Ok(true);
            }
            if Instant::now() >= deadline {
                return Err("Tray qualification timed out".into());
            }
            Ok(false)
        })();
        match progress {
            Ok(false) => {}
            done => {
                app.take();
                result = done.map(|_| ());
                *control = ControlFlow::Exit;
            }
        }
    });
    result?;
    println!("Tray qualification passed on {}", std::env::consts::OS);
    Ok(())
}
