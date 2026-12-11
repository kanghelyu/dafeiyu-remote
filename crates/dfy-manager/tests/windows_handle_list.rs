#![cfg(windows)]

#[path = "../src/process_command.rs"]
mod process_command;
#[path = "../src/windows_spawn.rs"]
mod windows_spawn;

use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use process_command::DfyCommand;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{GetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_TIMEOUT};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::System::Threading::{
    CreateEventW, CreateProcessW, GetCurrentProcess, GetProcessHandleCount, WaitForSingleObject,
    CREATE_NO_WINDOW, PROCESS_INFORMATION, STARTUPINFOW,
};

const SYNTHETIC_PASSWORD: &[u8] = b"synthetic-password-probe\n";
const CLOSE_REQUEST: &[u8] = &[1];
const CHILD_OK: &[u8] = b"HANDLE_PROBE_OK\n";

struct ChildGuard(Option<windows_spawn::Child>);

impl ChildGuard {
    fn process(&mut self) -> &mut windows_spawn::Child {
        self.0.as_mut().expect("child guard is armed")
    }

    fn disarm(&mut self) {
        self.0.take();
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[test]
fn explicit_handle_list_and_failed_spawn_cleanup() {
    let sentinel = create_inheritable_event();
    let sentinel_value = sentinel.as_raw_handle() as usize;
    assert_handle_is_inheritable(sentinel.as_raw_handle() as RawHandle);
    assert_eq!(
        unsafe { WaitForSingleObject(raw(&sentinel), 0) },
        WAIT_TIMEOUT
    );

    let probe = Path::new(env!("CARGO_BIN_EXE_dfy-manager-handle-probe"));
    run_probe(probe, "--close-pipe", sentinel_value, true);
    run_probe(probe, "--nul", sentinel_value, false);

    let missing_exe = std::env::temp_dir().join(format!(
        "dfy-manager-missing-{}-{}.exe",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    assert!(
        !missing_exe.exists(),
        "failure path must be a missing executable"
    );
    // Prime the native first-failure path outside the launcher before taking
    // the baseline; then the count detects handles retained by repeated
    // failures through the exact wrapper under test.
    warm_create_process_error(&missing_exe);
    let before = process_handle_count();
    for _ in 0..3 {
        let mut command = DfyCommand::new(&missing_exe);
        command.arg("--probe");
        let error = windows_spawn::spawn(&command, false)
            .err()
            .expect("missing executable must fail to start");
        assert!(error.to_string().contains("CreateProcessW"));
    }
    let after = process_handle_count();
    assert_eq!(after, before, "failed launches leaked parent handles");
    assert_eq!(
        unsafe { WaitForSingleObject(raw(&sentinel), 0) },
        WAIT_TIMEOUT
    );
}

fn run_probe(program: &Path, mode: &str, sentinel: usize, with_close: bool) {
    let mut command = DfyCommand::new(program);
    command
        .arg(mode)
        .arg(sentinel.to_string())
        .arg("synthetic \"quoted\" argument ending\\");
    let spawned = windows_spawn::spawn(&command, with_close).expect("spawn synthetic probe");
    let windows_spawn::SpawnedChild {
        child,
        mut stdin,
        mut stderr,
        mut close_request,
    } = spawned;
    let mut child = ChildGuard(Some(child));
    stdin
        .write_all(SYNTHETIC_PASSWORD)
        .expect("send synthetic stdin payload");
    drop(stdin);
    if let Some(mut request) = close_request.take() {
        request
            .write_all(CLOSE_REQUEST)
            .expect("send close-control frame");
        drop(request);
    }

    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.process().try_wait().expect("poll synthetic child") {
            break status;
        }
        assert!(Instant::now() < deadline, "synthetic child timed out");
        std::thread::sleep(Duration::from_millis(10));
    };
    child.disarm();
    let mut output = Vec::new();
    stderr
        .read_to_end(&mut output)
        .expect("read fixed synthetic result marker");
    assert!(
        status.success(),
        "synthetic child exit status: {status:?}, marker={output:?}"
    );
    assert_eq!(output, CHILD_OK);
}

fn create_inheritable_event() -> OwnedHandle {
    let mut events = Vec::with_capacity(128);
    for _ in 0..128 {
        events.push(create_event());
    }
    let sentinel = events.pop().expect("created synthetic sentinel");
    drop(events);
    sentinel
}

fn create_event() -> OwnedHandle {
    let attrs = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: true.into(),
    };
    let event = unsafe { CreateEventW(Some(&attrs), true, false, PCWSTR::null()) }
        .expect("create synthetic sentinel event");
    unsafe { OwnedHandle::from_raw_handle(event.0 as RawHandle) }
}

fn assert_handle_is_inheritable(handle: RawHandle) {
    let mut flags = 0;
    unsafe { GetHandleInformation(HANDLE(handle as *mut _), &mut flags) }
        .expect("read sentinel flags");
    assert_ne!(flags & HANDLE_FLAG_INHERIT.0, 0);
}

fn process_handle_count() -> u32 {
    let mut count = 0;
    unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) }
        .expect("count current process handles");
    count
}

fn warm_create_process_error(path: &Path) {
    let mut application: Vec<u16> = path.as_os_str().encode_wide().collect();
    application.push(0);
    let mut command_line = vec![b'"' as u16];
    command_line.extend(application.iter().copied().take(application.len() - 1));
    command_line.extend([b'"' as u16, 0]);
    let mut startup = STARTUPINFOW::default();
    startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    let mut info = PROCESS_INFORMATION::default();
    let result = unsafe {
        CreateProcessW(
            PCWSTR(application.as_ptr()),
            Some(PWSTR(command_line.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW,
            None,
            PCWSTR::null(),
            &startup,
            &mut info,
        )
    };
    assert!(result.is_err(), "warm-up executable must not exist");
    assert!(info.hProcess.is_invalid());
    assert!(info.hThread.is_invalid());
}

fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle() as *mut _)
}
