// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// Copyright (c) 2026 Dafeiyu Remote contributors

#![allow(unsafe_code)]

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_CONTROL_FLAGS,
    DESKTOP_READOBJECTS, UOI_NAME,
};

/// Checks the current input desktop without switching or elevating access.
pub fn interactive_session_available() -> bool {
    // SAFETY: OpenInputDesktop only opens the current input desktop for read access.
    let desktop = match unsafe {
        OpenInputDesktop(DESKTOP_CONTROL_FLAGS::default(), false, DESKTOP_READOBJECTS)
    } {
        Ok(desktop) => desktop,
        Err(_) => return false,
    };

    let available = (|| {
        let mut name = [0u16; 256];
        let mut needed = 0u32;
        // SAFETY: The buffer remains valid for the call and receives a NUL-terminated name.
        unsafe {
            GetUserObjectInformationW(
                HANDLE(desktop.0),
                UOI_NAME,
                Some(name.as_mut_ptr().cast()),
                (name.len() * std::mem::size_of::<u16>()) as u32,
                Some(&mut needed),
            )?;
        }
        let len = name
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(name.len());
        Ok::<bool, windows::core::Error>(is_interactive_desktop_name(&name[..len]))
    })()
    .unwrap_or(false);

    // SAFETY: The handle was returned by OpenInputDesktop and is closed exactly once.
    let _ = unsafe { CloseDesktop(desktop) };
    available
}

fn is_interactive_desktop_name(name: &[u16]) -> bool {
    let default = [
        b'd' as u16,
        b'e' as u16,
        b'f' as u16,
        b'a' as u16,
        b'u' as u16,
        b'l' as u16,
        b't' as u16,
    ];
    name.len() == default.len()
        && name
            .iter()
            .zip(default)
            .all(|(actual, expected)| ascii_lower(*actual) == expected)
}

fn ascii_lower(unit: u16) -> u16 {
    if ('A' as u16..='Z' as u16).contains(&unit) {
        unit + 32
    } else {
        unit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_default_interactive_desktop_is_accepted() {
        for name in ["Default", "dEFAULT"] {
            let units: Vec<u16> = name.encode_utf16().collect();
            assert!(is_interactive_desktop_name(&units));
        }
        for name in ["", "Winlogon", "UAC Desktop", "Default2"] {
            let units: Vec<u16> = name.encode_utf16().collect();
            assert!(!is_interactive_desktop_name(&units));
        }
    }
}
