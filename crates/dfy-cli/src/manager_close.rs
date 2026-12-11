#![allow(unsafe_code)]

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[cfg(not(windows))]
use anyhow::bail;
#[cfg(windows)]
use anyhow::Context;
use anyhow::Result;

#[cfg(any(windows, test))]
const CLOSE_FRAME: u8 = 0x01;

#[cfg(any(windows, test))]
fn is_close_frame(frame: &[u8]) -> bool {
    frame == [CLOSE_FRAME]
}

#[cfg(windows)]
pub fn start_listener() -> Result<Arc<AtomicBool>> {
    use std::fs::{File, OpenOptions};
    use std::io::Read;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use std::sync::OnceLock;
    use std::thread;
    use windows::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE};
    use windows::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_PIPE};
    use windows::Win32::System::Console::{GetStdHandle, SetStdHandle, STD_OUTPUT_HANDLE};
    use windows::Win32::System::Threading::GetCurrentProcess;

    static STDOUT_SINK: OnceLock<File> = OnceLock::new();

    anyhow::ensure!(
        STDOUT_SINK.get().is_none(),
        "Manager close channel was already initialized"
    );
    let inherited = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) }
        .context("Manager close channel is unavailable")?;
    anyhow::ensure!(
        unsafe { GetFileType(inherited) } == FILE_TYPE_PIPE,
        "Manager close channel must be an inherited pipe"
    );
    let process = unsafe { GetCurrentProcess() };
    let mut duplicated = HANDLE::default();
    unsafe {
        DuplicateHandle(
            process,
            inherited,
            process,
            &mut duplicated,
            0,
            false,
            DUPLICATE_SAME_ACCESS,
        )
    }
    .context("Could not take Manager close handle")?;
    let mut control = unsafe { File::from_raw_handle(duplicated.0) };
    let sink = OpenOptions::new()
        .write(true)
        .open("NUL")
        .context("Could not silence Manager child stdout")?;
    unsafe { SetStdHandle(STD_OUTPUT_HANDLE, HANDLE(sink.as_raw_handle())) }
        .context("Could not redirect Manager child stdout")?;
    STDOUT_SINK
        .set(sink)
        .map_err(|_| anyhow::anyhow!("Manager child stdout was already redirected"))?;

    let requested = Arc::new(AtomicBool::new(false));
    let notify = Arc::clone(&requested);
    thread::Builder::new()
        .name("dfy-manager-close".to_string())
        .spawn(move || {
            let mut frame = [0u8; 1];
            // EOF means the owning Manager went away; close cleanly. Any malformed
            // frame also fails closed. The channel carries no credential or command data.
            let should_close = match control.read(&mut frame) {
                Ok(1) => is_close_frame(&frame),
                Ok(0) | Err(_) => true,
                Ok(_) => false,
            };
            if should_close || !is_close_frame(&frame) {
                notify.store(true, std::sync::atomic::Ordering::Release);
            }
        })
        .context("Could not start Manager close reader")?;
    Ok(requested)
}

#[cfg(not(windows))]
pub fn start_listener() -> Result<Arc<AtomicBool>> {
    bail!("Manager close channel is supported only on Windows")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_channel_accepts_only_the_single_fixed_frame() {
        assert!(is_close_frame(&[CLOSE_FRAME]));
        assert!(!is_close_frame(&[]));
        assert!(!is_close_frame(&[CLOSE_FRAME, 0]));
        assert!(!is_close_frame(b"password\n"));
    }
}
