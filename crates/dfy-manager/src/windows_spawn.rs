use crate::process_command::DfyCommand;
use std::alloc::{alloc, dealloc, Layout};
use std::fs::{File, OpenOptions};
use std::io;
use std::mem::{size_of, size_of_val};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::{Mutex, MutexGuard};

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    GetHandleInformation, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, STILL_ACTIVE,
    WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::GetFileAttributesW;
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW};
use windows::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
    InitializeProcThreadAttributeList, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject, CREATE_NO_WINDOW, EXTENDED_STARTUPINFO_PRESENT, INFINITE,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

fn windows_error(operation: &str, error: windows::core::Error) -> io::Error {
    io::Error::other(format!(
        "{operation} failed (HRESULT 0x{:08X})",
        error.code().0 as u32
    ))
}

static PROCESS_SPAWN_LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn process_spawn_lock() -> io::Result<MutexGuard<'static, ()>> {
    PROCESS_SPAWN_LOCK
        .lock()
        .map_err(|_| io::Error::other("process spawn lock was poisoned"))
}

pub(crate) struct SpawnedChild {
    pub(crate) child: Child,
    pub(crate) stdin: File,
    pub(crate) stderr: File,
    pub(crate) close_request: Option<File>,
}

pub(crate) struct Child {
    process: OwnedHandle,
    #[allow(dead_code)]
    id: u32,
    status: Option<std::process::ExitStatus>,
}

impl Child {
    #[allow(dead_code)]
    pub(crate) fn id(&self) -> u32 {
        self.id
    }

    pub(crate) fn try_wait(&mut self) -> io::Result<Option<std::process::ExitStatus>> {
        if let Some(status) = self.status {
            return Ok(Some(status));
        }
        match unsafe { WaitForSingleObject(raw_handle(&self.process), 0) } {
            WAIT_OBJECT_0 => self.read_status().map(Some),
            WAIT_TIMEOUT => Ok(None),
            WAIT_FAILED => Err(io::Error::last_os_error()),
            _ => Err(io::Error::other("unexpected process wait result")),
        }
    }

    pub(crate) fn wait(&mut self) -> io::Result<std::process::ExitStatus> {
        if let Some(status) = self.status {
            return Ok(status);
        }
        match unsafe { WaitForSingleObject(raw_handle(&self.process), INFINITE) } {
            WAIT_OBJECT_0 => self.read_status(),
            WAIT_FAILED => Err(io::Error::last_os_error()),
            _ => Err(io::Error::other("unexpected process wait result")),
        }
    }

    pub(crate) fn kill(&mut self) -> io::Result<()> {
        if self.try_wait()?.is_some() {
            return Ok(());
        }
        unsafe { TerminateProcess(raw_handle(&self.process), 1) }
            .map_err(|error| windows_error("TerminateProcess", error))
    }

    fn read_status(&mut self) -> io::Result<std::process::ExitStatus> {
        let mut code = STILL_ACTIVE.0 as u32;
        unsafe { GetExitCodeProcess(raw_handle(&self.process), &mut code as *mut u32) }
            .map_err(|error| windows_error("GetExitCodeProcess", error))?;
        let status = std::os::windows::process::ExitStatusExt::from_raw(code);
        self.status = Some(status);
        Ok(status)
    }
}

pub(crate) fn spawn(command: &DfyCommand, with_close_channel: bool) -> io::Result<SpawnedChild> {
    let spawn_guard = process_spawn_lock()?;

    // CreatePipe starts with both ends noninheritable. Only the three child
    // standard handles are marked inheritable and listed below.
    let (stdin, stdin_child) = create_pipe(ChildPipeEnd::Reader)?;
    let (stderr, stderr_child) = create_pipe(ChildPipeEnd::Writer)?;
    let (close_request, stdout_child, stdout_null) = if with_close_channel {
        let (writer, reader) = create_pipe(ChildPipeEnd::Reader)?;
        (Some(writer), Some(reader), None)
    } else {
        let null = OpenOptions::new()
            .write(true)
            .open("NUL")
            .map_err(|error| io::Error::new(error.kind(), format!("open NUL: {error}")))?;
        set_inheritable(raw_file_handle(&null))?;
        (None, None, Some(null))
    };
    let stdout_handle = stdout_child
        .as_ref()
        .map(raw_handle)
        .or_else(|| stdout_null.as_ref().map(raw_file_handle))
        .ok_or_else(|| io::Error::other("missing explicit child stdout handle"))?;
    let stdin_handle = raw_handle(&stdin_child);
    let stderr_handle = raw_handle(&stderr_child);
    for handle in [stdin_handle, stdout_handle, stderr_handle] {
        ensure_inheritable(handle)?;
    }
    ensure_not_inheritable(raw_file_handle(&stdin))?;
    ensure_not_inheritable(raw_file_handle(&stderr))?;
    if let Some(writer) = &close_request {
        ensure_not_inheritable(raw_file_handle(writer))?;
    }

    let handles = [stdin_handle, stdout_handle, stderr_handle];
    let attribute_list = AttributeList::new(&handles)?;
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = stdin_handle;
    startup.StartupInfo.hStdOutput = stdout_handle;
    startup.StartupInfo.hStdError = stderr_handle;
    startup.lpAttributeList = attribute_list.as_raw();

    // Resolve bare names using Rust Command's order (app directory, system
    // directories, then PATH) before CreateProcessW. A NULL lpApplicationName
    // would also search the current directory, which Rust does not do unless
    // it appears in PATH and could shadow the intended dfy.exe.
    let resolved_program = resolve_program_path(&command.program)?;
    let application = wide_nul(resolved_program.as_os_str())?;
    let mut command_line = build_command_line(command)?;
    let mut process_info = PROCESS_INFORMATION::default();
    unsafe {
        CreateProcessW(
            PCWSTR(application.as_ptr()),
            Some(PWSTR(command_line.as_mut_ptr())),
            None,
            None,
            true,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW,
            None,
            PCWSTR::null(),
            &startup.StartupInfo,
            &mut process_info,
        )
    }
    .map_err(|error| windows_error("CreateProcessW", error))?;

    // CreateProcessW copied the listed handles. Close the child-side copies
    // before releasing the lock so a simultaneous Manager spawn cannot inherit
    // them from the parent process.
    let child = unsafe { OwnedHandle::from_raw_handle(process_info.hProcess.0) };
    let thread = unsafe { OwnedHandle::from_raw_handle(process_info.hThread.0) };
    let id = process_info.dwProcessId;
    drop(thread);
    drop(attribute_list);
    drop(stdin_child);
    drop(stderr_child);
    drop(stdout_child);
    drop(stdout_null);
    drop(spawn_guard);

    Ok(SpawnedChild {
        child: Child {
            process: child,
            id,
            status: None,
        },
        stdin,
        stderr,
        close_request,
    })
}

enum ChildPipeEnd {
    Reader,
    Writer,
}

fn create_pipe(child_end: ChildPipeEnd) -> io::Result<(File, OwnedHandle)> {
    let mut read_handle = HANDLE::default();
    let mut write_handle = HANDLE::default();
    unsafe { CreatePipe(&mut read_handle, &mut write_handle, None, 0) }
        .map_err(|error| windows_error("CreatePipe", error))?;

    let read = unsafe { OwnedHandle::from_raw_handle(read_handle.0) };
    let write = unsafe { OwnedHandle::from_raw_handle(write_handle.0) };
    match child_end {
        ChildPipeEnd::Reader => {
            set_inheritable(raw_handle(&read))?;
            ensure_not_inheritable(raw_handle(&write))?;
            Ok((File::from(write), read))
        }
        ChildPipeEnd::Writer => {
            set_inheritable(raw_handle(&write))?;
            ensure_not_inheritable(raw_handle(&read))?;
            Ok((File::from(read), write))
        }
    }
}

fn set_inheritable(handle: HANDLE) -> io::Result<()> {
    unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
        .map_err(|error| windows_error("SetHandleInformation", error))
}

fn ensure_inheritable(handle: HANDLE) -> io::Result<()> {
    let flags = handle_flags(handle)?;
    if flags & HANDLE_FLAG_INHERIT.0 == 0 {
        return Err(io::Error::other("child standard handle is not inheritable"));
    }
    Ok(())
}

fn ensure_not_inheritable(handle: HANDLE) -> io::Result<()> {
    let flags = handle_flags(handle)?;
    if flags & HANDLE_FLAG_INHERIT.0 != 0 {
        return Err(io::Error::other("parent handle unexpectedly inheritable"));
    }
    Ok(())
}

fn handle_flags(handle: HANDLE) -> io::Result<u32> {
    if handle.is_invalid() {
        return Err(io::Error::other("invalid standard handle"));
    }
    let mut flags = 0;
    unsafe { GetHandleInformation(handle, &mut flags) }
        .map_err(|error| windows_error("GetHandleInformation", error))?;
    Ok(flags)
}

struct AttributeList {
    storage: NonNull<u8>,
    layout: Layout,
    initialized: bool,
}

impl AttributeList {
    fn new(handles: &[HANDLE]) -> io::Result<Self> {
        let mut bytes = 0usize;
        // The sizing call is expected to fail while returning the required
        // size. It must not be treated as an initialized attribute list.
        let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut bytes) };
        if bytes == 0 {
            return Err(io::Error::last_os_error());
        }
        let layout = Layout::from_size_align(bytes, 16)
            .map_err(|_| io::Error::other("invalid process attribute-list size"))?;
        let storage = NonNull::new(unsafe { alloc(layout) })
            .ok_or_else(|| io::Error::other("allocate process attribute list failed"))?;
        if let Err(error) = unsafe {
            InitializeProcThreadAttributeList(
                Some(LPPROC_THREAD_ATTRIBUTE_LIST(storage.as_ptr().cast())),
                1,
                None,
                &mut bytes,
            )
        } {
            unsafe { dealloc(storage.as_ptr(), layout) };
            return Err(windows_error("InitializeProcThreadAttributeList", error));
        }
        let result = Self {
            storage,
            layout,
            initialized: true,
        };
        unsafe {
            UpdateProcThreadAttribute(
                result.as_raw(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                Some(handles.as_ptr().cast()),
                size_of_val(handles),
                None,
                None,
            )
        }
        .map_err(|error| windows_error("UpdateProcThreadAttribute", error))?;
        Ok(result)
    }

    fn as_raw(&self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.storage.as_ptr().cast())
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        if self.initialized {
            unsafe { DeleteProcThreadAttributeList(self.as_raw()) };
            self.initialized = false;
        }
        unsafe { dealloc(self.storage.as_ptr(), self.layout) };
    }
}

fn wide_nul(value: &std::ffi::OsStr) -> io::Result<Vec<u16>> {
    let mut wide: Vec<u16> = value.encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Windows path or argument contains NUL",
        ));
    }
    wide.push(0);
    Ok(wide)
}

fn build_command_line(command: &DfyCommand) -> io::Result<Vec<u16>> {
    let mut result = Vec::new();
    append_quoted(&mut result, command.program.as_os_str())?;
    for argument in &command.args {
        result.push(b' ' as u16);
        append_quoted(&mut result, argument)?;
    }
    result.push(0);
    Ok(result)
}

fn resolve_program_path(program: &Path) -> io::Result<PathBuf> {
    let encoded: Vec<u16> = program.as_os_str().encode_wide().collect();
    if encoded
        .iter()
        .any(|unit| *unit == b'\\' as u16 || *unit == b'/' as u16 || *unit == b':' as u16)
    {
        return Ok(program.to_path_buf());
    }
    if encoded.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "program name is empty",
        ));
    }

    let mut file_name = program.as_os_str().to_os_string();
    if !encoded.contains(&(b'.' as u16)) {
        file_name.push(".exe");
    }

    // Match std::process::Command's Windows search order for a bare name:
    // manager executable directory, system directory, Windows directory,
    // then inherited PATH. The current directory is deliberately excluded.
    let mut directories = Vec::new();
    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(directory) = current_exe.parent() {
            directories.push(directory.to_path_buf());
        }
    }
    if let Some(directory) = read_directory(|buffer| unsafe {
        GetSystemDirectoryW(Some(buffer))
    }) {
        directories.push(directory);
    }
    if let Some(directory) = read_directory(|buffer| unsafe {
        GetWindowsDirectoryW(Some(buffer))
    }) {
        directories.push(directory);
    }
    if let Some(path) = std::env::var_os("PATH") {
        directories.extend(std::env::split_paths(&path).filter(|path| !path.as_os_str().is_empty()));
    }

    for directory in directories {
        let candidate = directory.join(&file_name);
        if program_exists(&candidate) {
            return Ok(candidate);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "program was not found in the Windows executable search paths",
    ))
}

fn read_directory(mut get_directory: impl FnMut(&mut [u16]) -> u32) -> Option<PathBuf> {
    let mut buffer = vec![0u16; 260];
    for _ in 0..2 {
        let length = get_directory(&mut buffer) as usize;
        if length == 0 {
            return None;
        }
        if length < buffer.len() {
            buffer.truncate(length);
            while buffer.last() == Some(&0) {
                buffer.pop();
            }
            return Some(PathBuf::from(std::ffi::OsString::from_wide(&buffer)));
        }
        if length >= 32_768 {
            return None;
        }
        buffer.resize(length + 1, 0);
    }
    None
}

fn program_exists(path: &Path) -> bool {
    let Ok(wide) = wide_nul(path.as_os_str()) else {
        return false;
    };
    unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) != u32::MAX }
}

fn append_quoted(output: &mut Vec<u16>, argument: &std::ffi::OsStr) -> io::Result<()> {
    let value: Vec<u16> = argument.encode_wide().collect();
    if value.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Windows argument contains NUL",
        ));
    }
    output.push(b'"' as u16);
    let mut slashes = 0usize;
    for unit in value {
        if unit == b'\\' as u16 {
            slashes += 1;
        } else if unit == b'"' as u16 {
            output.extend(std::iter::repeat(b'\\' as u16).take(slashes * 2 + 1));
            output.push(unit);
            slashes = 0;
        } else {
            output.extend(std::iter::repeat(b'\\' as u16).take(slashes));
            output.push(unit);
            slashes = 0;
        }
    }
    output.extend(std::iter::repeat(b'\\' as u16).take(slashes * 2));
    output.push(b'"' as u16);
    Ok(())
}

fn raw_handle(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle() as *mut _)
}

fn raw_file_handle(file: &File) -> HANDLE {
    HANDLE(file.as_raw_handle() as *mut _)
}
