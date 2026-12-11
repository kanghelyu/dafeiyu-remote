// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// Copyright (c) 2026 Dafeiyu Remote contributors

//! Fail-closed acceptance gate for a same-desktop wireless second screen.
//! A host adapter must supply canonical OS path identities and physical pixel
//! rectangles from an authoritative read-only topology query. Enumeration
//! indices, friendly names and geometry are never identities.

use anyhow::{ensure, Context, Result};
use std::collections::BTreeSet;

/// One active route from a desktop source to a display target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActivePath {
    /// Canonical OS target identity, not an enumeration index.
    pub target: String,
    /// Canonical OS desktop source identity; mirrored targets share a source.
    pub source: String,
    /// Capture device identity reported for the source.
    pub capture_device: String,
    /// Upper-left coordinate in physical desktop pixels.
    pub origin: (i32, i32),
    /// Active physical pixel dimensions.
    pub size: (u32, u32),
    /// Active refresh (rational numerator and denominator in Hz).
    pub refresh: (u32, u32),
    /// OS rotation code, compared exactly for preserved paths.
    pub rotation: u32,
    /// True for the primary desktop source.
    pub primary: bool,
}

impl ActivePath {
    fn sane(&self) -> bool {
        !self.target.is_empty()
            && !self.source.is_empty()
            && !self.capture_device.is_empty()
            && self.size.0 != 0
            && self.size.1 != 0
            && self.refresh.0 != 0
            && self.refresh.1 != 0
    }

    fn overlaps(&self, other: &Self) -> bool {
        let (ax, ay) = (i64::from(self.origin.0), i64::from(self.origin.1));
        let (bx, by) = (i64::from(other.origin.0), i64::from(other.origin.1));
        ax < bx + i64::from(other.size.0)
            && bx < ax + i64::from(self.size.0)
            && ay < by + i64::from(other.size.1)
            && by < ay + i64::from(self.size.1)
    }
}

fn valid_snapshot(paths: &[ActivePath]) -> bool {
    let mut targets = BTreeSet::new();
    paths.iter().all(|p| p.sane() && targets.insert(&p.target))
}

/// Verify an extended display and return the one admissible capture device.
///
/// The exact owned target must have been independently established by the
/// connector lease. Do not substitute a target inferred from these snapshots.
/// The caller still must bind the returned identity uniquely to an OS capture
/// handle and revalidate before each bind or topology change. This function
/// neither applies a topology nor starts capture.
pub fn verify_extension<'a>(
    before: &[ActivePath],
    after: &'a [ActivePath],
    owned_target: &str,
) -> Result<&'a str> {
    ensure!(
        valid_snapshot(before) && valid_snapshot(after),
        "Invalid or ambiguous display topology"
    );
    ensure!(
        !before.is_empty() && before.iter().filter(|p| p.primary).count() == 1,
        "Second screen requires an unambiguous existing primary"
    );
    ensure!(
        !owned_target.is_empty() && before.iter().all(|p| p.target != owned_target),
        "Owned target was already active before this lease"
    );
    ensure!(
        after.len() == before.len() + 1 && before.iter().all(|p| after.contains(p)),
        "A pre-existing display changed or an unrelated display appeared"
    );
    let target = after
        .iter()
        .find(|p| p.target == owned_target)
        .context("Owned display target is not active")?;
    ensure!(!target.primary, "Owned display unexpectedly became primary");
    ensure!(
        before.iter().all(|p| {
            p.source != target.source
                && p.capture_device != target.capture_device
                && !p.overlaps(target)
        }),
        "Owned display shares a source or overlaps the pre-existing desktop"
    );
    Ok(&target.capture_device)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(target: &str, x: i32, primary: bool) -> ActivePath {
        ActivePath {
            target: target.to_owned(),
            source: format!("source-{target}"),
            capture_device: format!("device-{target}"),
            origin: (x, 0),
            size: (1920, 1080),
            refresh: (60, 1),
            rotation: 0,
            primary,
        }
    }

    #[test]
    fn accepts_owned_extension_at_negative_origin_and_ignores_query_order() {
        let physical = path("physical", 0, true);
        let second_physical = path("physical2", 1920, false);
        let after = [
            second_physical.clone(),
            path("owned", -1920, false),
            physical.clone(),
        ];
        assert_eq!(
            verify_extension(&[physical, second_physical], &after, "owned").unwrap(),
            "device-owned"
        );
    }

    #[test]
    fn never_substitutes_an_unrelated_or_missing_target() {
        let before = [path("physical", 0, true)];
        let after = [before[0].clone(), path("other", 1920, false)];
        assert!(verify_extension(&before, &after, "owned").is_err());
        assert!(verify_extension(&before, &before, "owned").is_err());
    }

    #[test]
    fn rejects_clone_overlap_and_capture_alias() {
        let before = [path("physical", 0, true)];
        for mut owned in [
            path("owned", 0, false),
            path("owned", 1920, false),
            path("owned", 1920, false),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, mut p)| {
            if i == 1 {
                p.source = before[0].source.clone();
            } else if i == 2 {
                p.capture_device = before[0].capture_device.clone();
            }
            p
        }) {
            assert!(
                verify_extension(&before, &[before[0].clone(), owned.clone()], "owned").is_err()
            );
            owned.primary = true;
            assert!(verify_extension(&before, &[before[0].clone(), owned], "owned").is_err());
        }
    }

    #[test]
    fn rejects_loss_or_change_of_existing_screen_and_duplicate_targets() {
        let before = [path("physical", 0, true)];
        let owned = path("owned", 1920, false);
        let mut changed = before[0].clone();
        changed.refresh = (120, 1);
        assert!(verify_extension(&before, &[changed, owned.clone()], "owned").is_err());
        assert!(verify_extension(&before, &[owned.clone(), owned], "owned").is_err());
    }
}
