// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// Copyright (C) 2025 Dafeiyu Remote Project

#![cfg(target_os = "linux")]

//! Opt-in Linux integration coverage. Run with:
//! `cargo test -p dfy-vdisplay --target x86_64-unknown-linux-gnu --test xvfb_integration -- --ignored`
//!
//! Requires Xvfb, xdpyinfo and xrandr on PATH. Only displays allocated by this test are
//! modified; the coexistence test reads an explicitly supplied disposable existing display.

use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::Context;
use dfy_vdisplay::{
    create_backend, linux_xvfb::XvfbBackend, VirtualDisplayBackend, VirtualDisplaySpec,
};

fn xdpyinfo(display: &str) -> String {
    let output = Command::new("xdpyinfo")
        .arg("-display")
        .arg(display)
        .env("DISPLAY", display)
        .output()
        .expect("start xdpyinfo");
    assert!(
        output.status.success(),
        "xdpyinfo {display} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn assert_geometry(display: &str, width: u32, height: u32) {
    let text = xdpyinfo(display);
    let dimensions = text
        .lines()
        .find(|line| line.trim_start().starts_with("dimensions:"))
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or_else(|| panic!("xdpyinfo {display} returned no dimensions"));
    assert_eq!(dimensions, format!("{width}x{height}"));
}

#[test]
#[ignore = "requires a Linux host with Xvfb, xdpyinfo and xrandr"]
fn creates_independent_displays_resizes_recovers_and_destroys() {
    let backend = create_backend().expect("create Linux backend");
    assert!(
        backend.is_available(),
        "install xvfb, x11-utils and x11-xserver-utils"
    );
    let first_spec = VirtualDisplaySpec::new(320, 240, 60, 96, "dfy-xvfb-integration-1");
    let second_spec = VirtualDisplaySpec::new(400, 300, 60, 96, "dfy-xvfb-integration-2");
    let first = backend
        .create(&first_spec)
        .expect("create first Xvfb display");
    let second = backend
        .create(&second_spec)
        .expect("create second Xvfb display");
    assert_ne!(first, second, "ids must be unique");

    // A separately constructed backend shares the per-user registry, demonstrating that
    // displays are independent of a particular control-plane instance.
    let observer = XvfbBackend::new().expect("create observer backend");
    let observer: Box<dyn VirtualDisplayBackend> = Box::new(observer);
    let listed = observer.list().expect("list through independent backend");
    assert!(listed.iter().any(|info| info.id == first && info.attached));
    assert!(listed.iter().any(|info| info.id == second && info.attached));

    // Public endpoints are available on the concrete backend without changing the trait.
    let control = XvfbBackend::new().expect("create endpoint backend");
    let first_display = control.display_name(first).expect("first display endpoint");
    let second_display = control
        .display_name(second)
        .expect("second display endpoint");
    assert_ne!(first_display, second_display);
    assert_geometry(&first_display, 320, 240);
    assert_geometry(&second_display, 400, 300);

    // A shrink must be performed live by xrandr --fb on the measured lab Xvfb.
    let pid_before_shrink = control.server_pid(first).unwrap();
    let shrunk = VirtualDisplaySpec::new(256, 192, 60, 96, "ignored-on-update");
    backend
        .update(first, &shrunk)
        .expect("live framebuffer shrink");
    assert_geometry(&first_display, 256, 192);
    assert_eq!(control.server_pid(first).unwrap(), pid_before_shrink);
    assert_geometry(&second_display, 400, 300);

    // Xvfb commonly rejects enlargement beyond its initial screen. update() must verify
    // that case and transparently recreate only this desktop under the same public id.
    let resized = VirtualDisplaySpec::new(640, 480, 60, 96, "ignored-on-update");
    backend.update(first, &resized).expect("verified resize");
    assert_geometry(&first_display, 640, 480);
    assert_geometry(&second_display, 400, 300);
    let first_info = backend
        .list()
        .unwrap()
        .into_iter()
        .find(|info| info.id == first)
        .unwrap();
    assert_eq!(first_info.spec.name_hint, first_spec.name_hint);

    let unchanged = backend
        .list()
        .unwrap()
        .into_iter()
        .find(|info| info.id == first)
        .unwrap()
        .spec;
    let refresh_change = VirtualDisplaySpec {
        refresh_hz: 75,
        ..unchanged
    };
    let error = backend.update(first, &refresh_change).unwrap_err();
    assert!(error.to_string().contains("unsupported"), "{error}");

    // Kill only the PID that the backend has verified as its own managed server.
    let old_pid = control.server_pid(first).unwrap();
    Command::new("kill")
        .arg("-KILL")
        .arg(old_pid.to_string())
        .status()
        .expect("send SIGKILL to integration Xvfb")
        .success()
        .then_some(())
        .expect("kill integration Xvfb");
    let deadline = Instant::now() + Duration::from_secs(3);
    while control.server_pid(first).ok() == Some(old_pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }

    // list() is the watchdog: it must recreate the dead server under the same public id.
    let recovered = backend
        .list()
        .expect("health-check display list")
        .into_iter()
        .find(|info| info.id == first)
        .expect("recreated display id remains stable");
    assert!(recovered.attached);
    assert_ne!(control.server_pid(first).unwrap(), old_pid);
    let recreated_display = control.display_name(first).unwrap();
    assert_geometry(
        &recreated_display,
        recovered.spec.width,
        recovered.spec.height,
    );
    assert_geometry(&second_display, 400, 300);

    backend.destroy(second).expect("destroy second display");
    assert!(backend.destroy(second).is_err(), "double destroy must fail");
    assert!(!second_display_is_connectable(&second_display));
    assert_geometry(
        &recreated_display,
        recovered.spec.width,
        recovered.spec.height,
    );
    backend.destroy(first).expect("destroy first display");
    assert!(!second_display_is_connectable(&recreated_display));
}

#[test]
#[ignore = "requires DFY_XVFB_EXISTING_DISPLAY and a disposable Linux X11 host"]
fn coexists_with_existing_display_and_isolates_capture_and_input() -> anyhow::Result<()> {
    use dfy_capture::LinuxCapturer;
    use dfy_input::{create_sink_on_display, InputEvent};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, CreateGCAux, Rectangle};

    let existing = std::env::var("DFY_XVFB_EXISTING_DISPLAY")
        .context("DFY_XVFB_EXISTING_DISPLAY must name a disposable existing X11 display")?;
    let parent_display = std::env::var("DISPLAY").ok();
    anyhow::ensure!(
        second_display_is_connectable(&existing),
        "existing display {existing} must be connectable"
    );
    let existing_info = xdpyinfo(&existing);
    let existing_monitors = LinuxCapturer::monitors_on_display(&existing)?;
    let mut existing_capture = LinuxCapturer::on_display(&existing, 0)?;
    let existing_before = existing_capture
        .capture(0)?
        .expect("existing display frame");
    let (observer, screen_index) = x11rb::connect(Some(existing.as_str()))?;
    let existing_root = observer.setup().roots[screen_index].root;
    let existing_pointer = observer.query_pointer(existing_root)?.reply()?;
    drop(observer);

    let backend = XvfbBackend::new()?;
    let spec = VirtualDisplaySpec::new(320, 240, 60, 96, "dfy-xvfb-coexistence");
    let id = backend.create(&spec)?;
    let endpoint = backend.display_name(id)?;
    assert_ne!(
        endpoint, existing,
        "managed display must use another X server"
    );
    assert_eq!(std::env::var("DISPLAY").ok(), parent_display);
    let mut virtual_capture = LinuxCapturer::on_display(&endpoint, 0)?;
    let virtual_before = virtual_capture.capture(0)?.expect("virtual display frame");
    assert_eq!((virtual_before.width, virtual_before.height), (320, 240));
    assert_eq!(
        LinuxCapturer::monitors_on_display(&existing)?,
        existing_monitors
    );

    let (connection, screen_index) = x11rb::connect(Some(endpoint.as_str()))?;
    let root = connection.setup().roots[screen_index].root;
    let gc = connection.generate_id()?;
    connection
        .create_gc(
            gc,
            root,
            &CreateGCAux {
                foreground: Some(0x00FF00),
                ..Default::default()
            },
        )?
        .check()?;
    connection
        .poly_fill_rectangle(
            root,
            gc,
            &[Rectangle {
                x: 0,
                y: 0,
                width: 320,
                height: 240,
            }],
        )?
        .check()?;
    connection.free_gc(gc)?.check()?;
    drop(connection);
    let virtual_after = virtual_capture.capture(0)?.expect("painted virtual frame");
    assert_eq!(virtual_before.data.len(), virtual_after.data.len());
    let changed_pixels = (0..virtual_before.data.len())
        .step_by(4)
        .filter(|&offset| {
            virtual_before.data[offset..offset + 4] != virtual_after.data[offset..offset + 4]
        })
        .count();
    assert!(
        changed_pixels > 0,
        "capture must read the selected X server"
    );
    assert!((0..virtual_after.data.len())
        .step_by(4)
        .any(|offset| virtual_after.data[offset..offset + 4] == [0, 255, 0, 255]));
    let existing_after = existing_capture.capture(0)?.unwrap();
    assert!(
        existing_after.data == existing_before.data,
        "virtual capture must not change the existing display"
    );

    let mut virtual_input = create_sink_on_display(&endpoint)?;
    virtual_input.inject(&InputEvent::MouseMoveAbs {
        x: 123,
        y: 234,
        width: 320,
        height: 240,
    })?;
    let (observer, screen_index) = x11rb::connect(Some(endpoint.as_str()))?;
    let root = observer.setup().roots[screen_index].root;
    let pointer = observer.query_pointer(root)?.reply()?;
    assert_eq!((pointer.root_x, pointer.root_y), (123, 234));
    drop(observer);
    let (observer, screen_index) = x11rb::connect(Some(existing.as_str()))?;
    let root = observer.setup().roots[screen_index].root;
    let pointer = observer.query_pointer(root)?.reply()?;
    assert_eq!(
        (pointer.root_x, pointer.root_y),
        (existing_pointer.root_x, existing_pointer.root_y)
    );
    drop(observer);

    backend.update(id, &VirtualDisplaySpec::new(256, 192, 60, 96, "ignored"))?;
    assert_geometry(&endpoint, 256, 192);
    assert_eq!(xdpyinfo(&existing), existing_info);
    assert_eq!(
        LinuxCapturer::monitors_on_display(&existing)?,
        existing_monitors
    );
    backend.destroy(id)?;
    assert!(second_display_is_connectable(&existing));
    assert_eq!(xdpyinfo(&existing), existing_info);
    assert!(
        existing_capture.capture(0)?.unwrap().data == existing_before.data,
        "destroying the managed display must not change the existing display"
    );
    assert_eq!(std::env::var("DISPLAY").ok(), parent_display);
    Ok(())
}

fn second_display_is_connectable(display: &str) -> bool {
    Command::new("xdpyinfo")
        .arg("-display")
        .arg(display)
        .env("DISPLAY", display)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}
