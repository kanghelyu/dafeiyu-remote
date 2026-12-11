// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// Copyright (c) 2026 Dafeiyu Remote contributors

//! Read-only Windows display topology adapter for second-screen verification.

use anyhow::{bail, ensure, Context, Result};
use windows::Win32::{
    Devices::Display::{
        DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
        DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO,
        DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, DISPLAYCONFIG_PATH_INFO,
        DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
    },
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LUID},
};

use crate::second_screen::{verify_extension, ActivePath};

/// Exact Windows target identity returned by IddCxMonitorArrival and CCD.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CcdTargetKey {
    /// Signed high half of the OS adapter LUID.
    pub adapter_high: i32,
    /// Unsigned low half of the OS adapter LUID.
    pub adapter_low: u32,
    /// OS target ID (not the Dafeiyu connector slot).
    pub target_id: u32,
}

/// Active CCD path plus its numeric OS target identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CcdActivePath {
    /// Identifies the target even when two displays have identical modes.
    pub target: CcdTargetKey,
    /// Normalized identity and desktop mode for independent validation.
    pub path: ActivePath,
}

/// Validate an already-active extension for exactly the target returned by the owner lease.
///
/// This function does not locate a lease or grant authority to activate a display.
pub fn verify_owned_extension(
    before: &[CcdActivePath],
    after: &[CcdActivePath],
    owned: CcdTargetKey,
) -> Result<String> {
    ensure!(
        before.iter().all(|p| p.target != owned),
        "Owned CCD target was already active before the lease"
    );
    ensure!(
        before
            .iter()
            .all(|p| after.iter().filter(|q| *q == p).count() == 1),
        "A pre-existing CCD identity changed"
    );
    let mut matching = after.iter().filter(|p| p.target == owned);
    let owned_path = matching.next().context("Owned CCD target not active")?;
    ensure!(matching.next().is_none(), "Ambiguous owned CCD target");
    let left: Vec<ActivePath> = before.iter().map(|p| p.path.clone()).collect();
    let right: Vec<ActivePath> = after.iter().map(|p| p.path.clone()).collect();
    Ok(verify_extension(&left, &right, &owned_path.path.target)?.to_owned())
}

fn name(buf: &[u16]) -> Result<String> {
    let end = buf
        .iter()
        .position(|&c| c == 0)
        .context("Missing name terminator")?;
    ensure!(end != 0, "Windows returned an empty display identity");
    Ok(String::from_utf16(&buf[..end])?.to_lowercase())
}

fn adapter_key(id: LUID) -> (i32, u32) {
    (id.HighPart, id.LowPart)
}

fn snapshot_path(
    path: &DISPLAYCONFIG_PATH_INFO,
    modes: &[DISPLAYCONFIG_MODE_INFO],
) -> Result<CcdActivePath> {
    let src = path.sourceInfo;
    let dst = path.targetInfo;
    ensure!(
        dst.targetAvailable.as_bool(),
        "Active target is not available"
    );
    // SAFETY: the non-virtual-mode-aware query below uses the full-width mode index.
    let index = unsafe { src.Anonymous.modeInfoIdx } as usize;
    let mode = modes
        .get(index)
        .context("Active source has no usable mode")?;
    ensure!(
        mode.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE
            && mode.id == src.id
            && adapter_key(mode.adapterId) == adapter_key(src.adapterId),
        "Active source mode identity mismatch"
    );
    // SAFETY: the checked mode discriminant above is SOURCE.
    let mode = unsafe { mode.Anonymous.sourceMode };

    let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: dst.adapterId,
            id: dst.id,
        },
        ..Default::default()
    };
    let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: src.adapterId,
            id: src.id,
        },
        ..Default::default()
    };
    // SAFETY: both pointers are to the leading header of a correctly sized C
    // request; the matching request kinds limit each synchronous output write.
    let target_status = unsafe {
        DisplayConfigGetDeviceInfo(
            std::ptr::addr_of_mut!(target).cast::<DISPLAYCONFIG_DEVICE_INFO_HEADER>(),
        )
    };
    let source_status = unsafe {
        DisplayConfigGetDeviceInfo(
            std::ptr::addr_of_mut!(source).cast::<DISPLAYCONFIG_DEVICE_INFO_HEADER>(),
        )
    };
    ensure!(
        target_status == 0 && source_status == 0,
        "Could not obtain active display identities ({target_status}, {source_status})"
    );

    let (high, low) = adapter_key(src.adapterId);
    let origin = (mode.position.x, mode.position.y);
    let (adapter_high, adapter_low) = adapter_key(dst.adapterId);
    Ok(CcdActivePath {
        target: CcdTargetKey {
            adapter_high,
            adapter_low,
            target_id: dst.id,
        },
        path: ActivePath {
            target: name(&target.monitorDevicePath)?,
            source: format!("{high:08x}:{low:08x}:{}", src.id),
            capture_device: name(&source.viewGdiDeviceName)?,
            origin,
            size: (mode.width, mode.height),
            refresh: (dst.refreshRate.Numerator, dst.refreshRate.Denominator),
            rotation: dst.rotation.0 as u32,
            primary: origin == (0, 0),
        },
    })
}

/// Read the current interactive desktop's active paths without changing anything.
///
/// The output alone does not establish ownership of any target. A later
/// lease-to-monitor identity bridge must supply that independently.
pub fn active_paths() -> Result<Vec<CcdActivePath>> {
    // Windows may reconfigure between the sizing and snapshot calls.
    for _ in 0..4 {
        let (mut paths_len, mut modes_len) = (0, 0);
        let flags = QDC_ONLY_ACTIVE_PATHS;
        // SAFETY: both counts point to valid writable integers.
        let size_result =
            unsafe { GetDisplayConfigBufferSizes(flags, &mut paths_len, &mut modes_len) };
        if size_result == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        ensure!(
            size_result == ERROR_SUCCESS,
            "Display sizing failed ({})",
            size_result.0
        );
        ensure!(
            (1..=4096).contains(&paths_len) && (1..=8192).contains(&modes_len),
            "Display topology has invalid or excessive counts"
        );
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); paths_len as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); modes_len as usize];
        // SAFETY: each pointer has the capacity in its paired count. A topology ID
        // is neither needed nor allowed with QDC_ONLY_ACTIVE_PATHS.
        let result = unsafe {
            QueryDisplayConfig(
                flags,
                &mut paths_len,
                paths.as_mut_ptr(),
                &mut modes_len,
                modes.as_mut_ptr(),
                None,
            )
        };
        if result == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        ensure!(
            result == ERROR_SUCCESS,
            "Display query failed ({})",
            result.0
        );
        ensure!(
            paths_len as usize <= paths.len() && modes_len as usize <= modes.len(),
            "Display query returned invalid lengths"
        );
        return paths[..paths_len as usize]
            .iter()
            .map(|p| snapshot_path(p, &modes[..modes_len as usize]))
            .collect();
    }
    bail!("Display topology kept changing during the read-only query")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_canonical_and_require_real_os_identity() {
        assert_eq!(name(&[65, 66, 0, 67]).unwrap(), "ab");
        assert!(name(&[0]).is_err());
        assert!(name(&[65]).is_err());
        assert!(name(&[0xd800, 0]).is_err());
    }

    fn row(id: u32, x: i32) -> CcdActivePath {
        let target = CcdTargetKey {
            adapter_high: 1,
            adapter_low: 2,
            target_id: id,
        };
        CcdActivePath {
            target,
            path: ActivePath {
                target: format!("path-{id}"),
                source: format!("source-{id}"),
                capture_device: format!("capture-{id}"),
                origin: (x, 0),
                size: (1920, 1080),
                refresh: (60, 1),
                rotation: 0,
                primary: x == 0,
            },
        }
    }

    #[test]
    fn target_is_bound_by_exact_driver_key_not_same_mode() {
        let physical = row(7, 0);
        let extension = row(8, 1920);
        let before = [physical.clone()];
        let after = [extension.clone(), physical.clone()];
        assert_eq!(
            verify_owned_extension(&before, &after, extension.target).unwrap(),
            "capture-8"
        );
        let mut wrong_key = extension.target;
        wrong_key.adapter_low += 1;
        assert!(verify_owned_extension(&before, &after, wrong_key).is_err());
        let mut duplicate = extension.clone();
        duplicate.path.target = "new friendly identity".to_owned();
        assert!(verify_owned_extension(
            &before,
            &[physical, extension.clone(), duplicate],
            extension.target
        )
        .is_err());
    }

    #[test]
    #[ignore = "requires access to a real interactive Windows display"]
    fn interactive_display_snapshot_smoke() -> Result<()> {
        let paths = active_paths()?;
        ensure!(
            !paths.is_empty(),
            "There is no active physical or virtual display"
        );
        ensure!(
            paths.iter().any(|p| p.path.primary),
            "No primary display seen"
        );
        println!(
            "Read {} active display paths; no config changed",
            paths.len()
        );
        Ok(())
    }
}
