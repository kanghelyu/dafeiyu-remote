#[cfg(windows)]
fn main() {
    use std::io::{Read, Write};
    use std::os::windows::io::{FromRawHandle, IntoRawHandle, RawHandle};

    use windows::Win32::Foundation::{GetHandleInformation, HANDLE};
    use windows::Win32::Storage::FileSystem::{GetFileType, FILE_TYPE_CHAR, FILE_TYPE_PIPE};
    use windows::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };

    const OK: &[u8] = b"HANDLE_PROBE_OK\n";
    const FAIL: &[u8] = b"HANDLE_PROBE_FAILED\n";

    let result = (|| -> Result<(), ()> {
        let mut args = std::env::args_os().skip(1);
        let mode = args.next().ok_or(())?;
        let sentinel = args
            .next()
            .and_then(|arg| arg.to_string_lossy().parse::<usize>().ok())
            .ok_or(())?;
        if args.next().as_deref()
            != Some(std::ffi::OsStr::new(
                "synthetic \"quoted\" argument ending\\",
            ))
            || args.next().is_some()
        {
            return Err(());
        }

        let sentinel = HANDLE(sentinel as *mut _);
        let mut flags = 0;
        if unsafe { GetHandleInformation(sentinel, &mut flags) }.is_ok() {
            return Err(());
        }

        let stdin = unsafe { GetStdHandle(STD_INPUT_HANDLE) }.map_err(|_| ())?;
        let stdout = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) }.map_err(|_| ())?;
        let stderr = unsafe { GetStdHandle(STD_ERROR_HANDLE) }.map_err(|_| ())?;
        if stdin.is_invalid() || stdout.is_invalid() || stderr.is_invalid() {
            return Err(());
        }
        if unsafe { GetFileType(stdin) } != FILE_TYPE_PIPE
            || unsafe { GetFileType(stderr) } != FILE_TYPE_PIPE
        {
            return Err(());
        }

        let mut password = Vec::new();
        std::io::stdin()
            .read_to_end(&mut password)
            .map_err(|_| ())?;
        if password != b"synthetic-password-probe\n" {
            return Err(());
        }

        if mode == "--close-pipe" {
            if unsafe { GetFileType(stdout) } != FILE_TYPE_PIPE {
                return Err(());
            }
            let mut control = unsafe { std::fs::File::from_raw_handle(stdout.0 as RawHandle) };
            let mut frame = [0u8; 1];
            control.read_exact(&mut frame).map_err(|_| ())?;
            if frame != [1] {
                let _ = control.into_raw_handle();
                return Err(());
            }
            let mut extra = [0u8; 1];
            if control.read(&mut extra).map_err(|_| ())? != 0 {
                let _ = control.into_raw_handle();
                return Err(());
            }
            let _ = control.into_raw_handle();
        } else if mode == "--nul" {
            if unsafe { GetFileType(stdout) } != FILE_TYPE_CHAR {
                return Err(());
            }
        } else {
            return Err(());
        }

        let _ = stderr;
        Ok(())
    })();

    if result.is_ok() {
        let _ = std::io::stderr().write_all(OK);
        std::process::exit(0);
    }
    let _ = std::io::stderr().write_all(FAIL);
    std::process::exit(1);
}

#[cfg(not(windows))]
fn main() {}
