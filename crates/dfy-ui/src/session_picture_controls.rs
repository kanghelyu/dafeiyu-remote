#![forbid(unsafe_code)]
// Pure session-scoped quality-control intent gate. No I/O, no network, no UI.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Config {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub kbps: u32,
}

/// Quick presets change the requested FPS/bitrate draft only. Resolution is kept.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QualityPreset {
    Smooth,
    Standard,
    Sharp,
    Custom,
}

impl Default for QualityPreset {
    fn default() -> Self {
        Self::Custom
    }
}

impl QualityPreset {
    pub const fn values(self) -> Option<(u32, u32)> {
        match self {
            Self::Smooth => Some((30, 4_000)),
            Self::Standard => Some((60, 8_000)),
            Self::Sharp => Some((60, 12_000)),
            Self::Custom => None,
        }
    }

    const fn from_config(config: Config) -> Self {
        match (config.fps, config.kbps) {
            (30, 4_000) => Self::Smooth,
            (60, 8_000) => Self::Standard,
            (60, 12_000) => Self::Sharp,
            _ => Self::Custom,
        }
    }
}

impl Config {
    /// Exact local pre-validation; mirrors `quality_control_envelope` bounds.
    /// Nothing is silently clamped.
    pub fn valid(self) -> bool {
        self.width > 0
            && self.height > 0
            && self.width % 2 == 0
            && self.height % 2 == 0
            && (1..=120).contains(&self.fps)
            && (100..=100_000).contains(&self.kbps)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Edit {
    Fps(u32),
    BitrateKbps(u32),
    Resolution { width: u32, height: u32 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Submit {
    Apply,
    Reset,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Intent {
    /// All four fields positive.
    Apply(Config),
    /// Wire all-zero reset; no fields are mixed.
    Reset,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Observed {
    /// Unknown until a real sample arrives.
    pub fps: Option<u32>,
    /// Unknown until a real sample arrives.
    pub kbps: Option<u32>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Hint {
    NoSession,
    HostControlDenied,
    WaitingForConfig,
    InvalidDraft,
    Cooldown,
    /// A request was sent. There is no correlated protocol ack in this increment.
    PendingNoAck,
    Ready,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Status {
    /// Editable requested-max draft. Never changed by stats/adaptive samples.
    pub requested: Option<Config>,
    pub preset: QualityPreset,
    /// Last host `VideoConfig`: configured, not acknowledged.
    pub configured: Option<Config>,
    /// Measured presentation/throughput samples.
    pub observed: Observed,
    /// Host authorization snapshot: permission + capability + active lease.
    /// This is not local remote-input state.
    pub control_allowed: bool,
    pub can_apply: bool,
    pub can_reset: bool,
    pub pending_no_ack: bool,
    pub hint: Hint,
}

const SUBMIT_COOLDOWN_MS: u64 = 1_000;

#[derive(Default)]
pub struct PictureControls {
    epoch: Option<u64>,
    control_allowed: bool,
    configured: Option<Config>,
    draft: Option<Config>,
    preset: QualityPreset,
    observed: Observed,
    last_sent_ms: Option<u64>,
    pending_no_ack: bool,
}

impl PictureControls {
    /// New session generation. Clears all drafts, config, samples, cooldown and pending hint.
    pub fn start(&mut self, epoch: u64, control_allowed: bool) {
        *self = Self {
            epoch: Some(epoch),
            control_allowed,
            ..Self::default()
        };
    }

    pub fn stop(&mut self, epoch: u64) {
        if self.epoch == Some(epoch) {
            *self = Self::default();
        }
    }

    /// Update the authorization snapshot without resetting the user's editable draft.
    pub fn set_allowed(&mut self, epoch: u64, control_allowed: bool) {
        if self.epoch == Some(epoch) {
            self.control_allowed = control_allowed;
        }
    }

    /// Host `VideoConfig`. `seed_request_if_empty` is only for the first
    /// compatible resolved config; later adaptive configs update `configured` only.
    pub fn configure(&mut self, epoch: u64, config: Config, seed_request_if_empty: bool) -> bool {
        if self.epoch != Some(epoch) || !config.valid() {
            return false;
        }
        self.configured = Some(config);
        if seed_request_if_empty && self.draft.is_none() {
            self.draft = Some(config);
            self.preset = QualityPreset::from_config(config);
        }
        true
    }

    /// Measured FPS/throughput. Never touches `draft` or `configured`.
    #[allow(dead_code)] // 由 picture_editor 转发；编辑器当前未接入该调用。
    pub fn observe_stats(&mut self, epoch: u64, fps: u32, kbps: u32) -> bool {
        if self.epoch != Some(epoch) {
            return false;
        }
        self.observed = Observed {
            fps: Some(fps),
            kbps: Some(kbps),
        };
        true
    }

    /// Local edit only. No send path exists here.
    pub fn edit(&mut self, epoch: u64, edit: Edit) -> bool {
        if self.epoch != Some(epoch) || !self.control_allowed {
            return false;
        }
        let Some(draft) = self.draft.as_mut() else {
            return false;
        };
        match edit {
            Edit::Fps(fps) => {
                draft.fps = fps;
                self.preset = QualityPreset::Custom;
            }
            Edit::BitrateKbps(kbps) => {
                draft.kbps = kbps;
                self.preset = QualityPreset::Custom;
            }
            Edit::Resolution { width, height } => {
                draft.width = width;
                draft.height = height;
                self.preset = QualityPreset::Custom;
            }
        }
        true
    }

    pub fn select_preset(&mut self, epoch: u64, preset: QualityPreset) -> bool {
        if self.epoch != Some(epoch) || !self.control_allowed {
            return false;
        }
        if let Some((fps, kbps)) = preset.values() {
            let Some(draft) = self.draft.as_mut() else {
                return false;
            };
            draft.fps = fps;
            draft.kbps = kbps;
        } else if self.draft.is_none() {
            return false;
        }
        self.preset = preset;
        true
    }

    fn cooled_down(&self, now_ms: u64) -> bool {
        self.last_sent_ms.map_or(true, |last| {
            now_ms.saturating_sub(last) >= SUBMIT_COOLDOWN_MS
        })
    }

    /// The only method that produces a wire intent.
    /// Cooldown and pending state are committed before returning, so two rapid
    /// Apply events cannot both submit while one send is in flight.
    pub fn submit(&mut self, epoch: u64, now_ms: u64, submit: Submit) -> Option<Intent> {
        if self.epoch != Some(epoch)
            || !self.control_allowed
            || self.configured.is_none()
            || !self.cooled_down(now_ms)
        {
            return None;
        }

        let intent = match submit {
            Submit::Apply => Intent::Apply(self.draft.filter(|d| d.valid())?),
            Submit::Reset => Intent::Reset,
        };

        self.last_sent_ms = Some(now_ms);
        self.pending_no_ack = true;
        Some(intent)
    }

    /// Send failed or was rejected before reaching the stream. Keep cooldown,
    /// but do not leave a false "sent" hint.
    pub fn note_send_failed(&mut self, epoch: u64) {
        if self.epoch == Some(epoch) {
            self.pending_no_ack = false;
        }
    }

    pub fn snapshot(&self, now_ms: u64) -> Status {
        let active = self.epoch.is_some();
        let cooled_down = self.cooled_down(now_ms);
        let draft_valid = self.draft.is_some_and(|d| d.valid());

        let can_apply = active
            && self.control_allowed
            && self.configured.is_some()
            && cooled_down
            && draft_valid;
        let can_reset = active && self.control_allowed && self.configured.is_some() && cooled_down;

        let hint = if !active {
            Hint::NoSession
        } else if !self.control_allowed {
            Hint::HostControlDenied
        } else if self.configured.is_none() {
            Hint::WaitingForConfig
        } else if !draft_valid {
            Hint::InvalidDraft
        } else if self.pending_no_ack {
            // A later VideoConfig is not treated as an ack.
            Hint::PendingNoAck
        } else if !cooled_down {
            Hint::Cooldown
        } else {
            Hint::Ready
        };

        Status {
            requested: self.draft,
            preset: self.preset,
            configured: self.configured,
            observed: self.observed,
            control_allowed: self.control_allowed,
            can_apply,
            can_reset,
            pending_no_ack: self.pending_no_ack,
            hint,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Config = Config {
        width: 1920,
        height: 1080,
        fps: 60,
        kbps: 8_000,
    };

    fn active() -> PictureControls {
        let mut controls = PictureControls::default();
        controls.start(1, true);
        controls
    }

    #[test]
    fn defaults_are_unknown_and_never_send_automatically() {
        let mut controls = PictureControls::default();
        let status = controls.snapshot(0);
        assert_eq!(status.hint, Hint::NoSession);
        assert_eq!(status.requested, None);
        assert_eq!(status.configured, None);
        assert_eq!(status.observed, Observed::default());
        assert!(!status.control_allowed);
        assert!(!status.can_apply);
        assert!(!status.can_reset);
        assert_eq!(controls.submit(0, 0, Submit::Apply), None);

        controls.start(1, true);
        assert_eq!(controls.snapshot(0).hint, Hint::WaitingForConfig);
        assert!(!controls.edit(1, Edit::Fps(90))); // no draft yet
        assert_eq!(controls.submit(1, 0, Submit::Apply), None);
        assert_eq!(controls.submit(1, 0, Submit::Reset), None);
    }

    #[test]
    fn first_config_seeds_request_but_is_not_an_ack() {
        let mut controls = active();

        assert!(controls.configure(1, BASE, true));
        assert_eq!(controls.snapshot(0).requested, Some(BASE));
        assert_eq!(controls.snapshot(0).configured, Some(BASE));
        assert_eq!(controls.snapshot(0).observed, Observed::default());

        assert_eq!(
            controls.submit(1, 0, Submit::Apply),
            Some(Intent::Apply(BASE))
        );
        let status = controls.snapshot(0);
        assert_eq!(status.hint, Hint::PendingNoAck);
        assert!(status.pending_no_ack);
        assert!(!status.can_apply); // cooldown

        let adapted = Config {
            fps: 20,
            kbps: 1_500,
            ..BASE
        };
        assert!(controls.configure(1, adapted, false));
        let status = controls.snapshot(1_000);
        assert_eq!(status.configured, Some(adapted));
        assert_eq!(status.requested, Some(BASE));
        assert_eq!(status.hint, Hint::PendingNoAck); // still not success/ack
        assert!(status.can_apply); // cooldown elapsed; pending hint remains
    }

    #[test]
    fn edits_are_independent_and_adaptive_or_measured_samples_do_not_replace_them() {
        let mut controls = active();
        assert!(controls.configure(1, BASE, true));

        assert!(controls.edit(1, Edit::Fps(90)));

        let adapted = Config {
            fps: 20,
            kbps: 1_500,
            ..BASE
        };
        assert!(controls.configure(1, adapted, false));
        assert!(controls.observe_stats(1, 18, 1_200));
        assert!(controls.edit(1, Edit::BitrateKbps(6_000)));

        assert_eq!(
            controls.submit(1, 0, Submit::Apply),
            Some(Intent::Apply(Config {
                fps: 90,
                kbps: 6_000,
                ..BASE
            }))
        );

        let status = controls.snapshot(0);
        assert_eq!(status.configured, Some(adapted));
        assert_eq!(
            status.observed,
            Observed {
                fps: Some(18),
                kbps: Some(1_200),
            }
        );
        assert_eq!(
            status.requested,
            Some(Config {
                fps: 90,
                kbps: 6_000,
                ..BASE
            })
        );
    }

    #[test]
    fn extreme_values_are_exact_and_mixed_zero_apply_is_rejected() {
        let mut controls = active();
        assert!(controls.configure(1, BASE, true));

        let extreme = Config {
            width: 3_840,
            height: 2_160,
            fps: 120,
            kbps: 100_000,
        };
        assert!(controls.edit(
            1,
            Edit::Resolution {
                width: extreme.width,
                height: extreme.height,
            }
        ));
        assert!(controls.edit(1, Edit::Fps(extreme.fps)));
        assert!(controls.edit(1, Edit::BitrateKbps(extreme.kbps)));
        assert_eq!(
            controls.submit(1, 0, Submit::Apply),
            Some(Intent::Apply(extreme))
        );

        // No silent clamp and no partial/mixed-zero wire request.
        assert!(controls.edit(1, Edit::Fps(0)));
        assert!(controls.edit(1, Edit::BitrateKbps(0)));
        assert_eq!(controls.submit(1, 1_000, Submit::Apply), None);
        assert_eq!(controls.snapshot(1_000).hint, Hint::InvalidDraft);

        assert!(controls.edit(
            1,
            Edit::Resolution {
                width: 0,
                height: 2_160
            }
        ));
        assert_eq!(controls.submit(1, 2_000, Submit::Apply), None);

        assert!(controls.edit(
            1,
            Edit::Resolution {
                width: BASE.width,
                height: BASE.height,
            }
        ));
        assert!(controls.edit(1, Edit::Fps(BASE.fps)));
        assert!(controls.edit(1, Edit::BitrateKbps(BASE.kbps)));
        assert_eq!(
            controls.submit(1, 2_000, Submit::Apply),
            Some(Intent::Apply(BASE))
        );
    }

    #[test]
    fn view_only_or_unsupported_session_keeps_quality_controls_disabled() {
        let mut controls = PictureControls::default();
        controls.start(1, false); // denied permission/capability/lease snapshot
        assert!(controls.configure(1, BASE, true));

        let status = controls.snapshot(0);
        assert_eq!(status.hint, Hint::HostControlDenied);
        assert!(!status.can_apply);
        assert!(!status.can_reset);

        assert_eq!(controls.submit(1, 0, Submit::Apply), None);
        assert_eq!(controls.submit(1, 0, Submit::Reset), None);

        assert!(!controls.edit(1, Edit::Fps(90)));
        assert!(!controls.select_preset(1, QualityPreset::Smooth));
        assert_eq!(controls.snapshot(0).requested, Some(BASE));
    }

    #[test]
    fn preset_only_updates_draft_and_manual_edits_select_custom() {
        let mut controls = active();
        assert!(controls.configure(1, BASE, true));
        assert_eq!(controls.snapshot(0).preset, QualityPreset::Standard);
        assert!(controls.select_preset(1, QualityPreset::Smooth));
        assert_eq!(
            controls.snapshot(0).requested,
            Some(Config {
                fps: 30,
                kbps: 4_000,
                ..BASE
            })
        );
        assert!(!controls.snapshot(0).pending_no_ack);
        assert_eq!(
            controls.submit(1, 0, Submit::Apply),
            Some(Intent::Apply(Config {
                fps: 30,
                kbps: 4_000,
                ..BASE
            }))
        );

        controls.note_send_failed(1);
        assert!(controls.edit(1, Edit::Fps(45)));
        assert_eq!(controls.snapshot(1_000).preset, QualityPreset::Custom);
        let draft = controls.snapshot(1_000).requested;
        assert_eq!(
            controls.submit(1, 1_000, Submit::Reset),
            Some(Intent::Reset)
        );
        assert_eq!(controls.snapshot(1_000).requested, draft); // reset keeps local draft
    }

    #[test]
    fn fresh_reconnect_and_close_clear_session_state() {
        let mut controls = active();
        assert!(controls.configure(1, BASE, true));
        assert!(controls.edit(1, Edit::Fps(90)));
        assert!(controls.observe_stats(1, 30, 3_000));
        assert_eq!(
            controls.submit(1, 50, Submit::Apply),
            Some(Intent::Apply(Config { fps: 90, ..BASE }))
        );

        // Reconnect: new epoch, all draft/config/observed/pending/cooldown cleared.
        controls.start(2, true);
        let status = controls.snapshot(0);
        assert_eq!(status.hint, Hint::WaitingForConfig);
        assert_eq!(status.requested, None);
        assert_eq!(status.configured, None);
        assert_eq!(status.observed, Observed::default());
        assert!(!status.pending_no_ack);

        // Old-epoch messages are ignored.
        assert!(!controls.edit(1, Edit::Fps(30)));
        assert!(!controls.configure(1, BASE, true));
        assert!(!controls.observe_stats(1, 30, 3_000));
        assert_eq!(controls.submit(1, 0, Submit::Apply), None);

        // New epoch has no inherited cooldown.
        assert!(controls.configure(2, BASE, true));
        assert_eq!(
            controls.submit(2, 0, Submit::Apply),
            Some(Intent::Apply(BASE))
        );

        controls.stop(2);
        assert_eq!(controls.submit(2, 1_000, Submit::Reset), None);
        assert_eq!(controls.snapshot(1_000).hint, Hint::NoSession);
    }

    #[test]
    fn backpressure_keeps_cooldown_and_reset_uses_special_intent() {
        let mut controls = active();
        assert!(controls.configure(1, BASE, true));

        assert_eq!(
            controls.submit(1, 10, Submit::Apply),
            Some(Intent::Apply(BASE))
        );
        assert_eq!(controls.submit(1, 10, Submit::Apply), None); // double-submit race
        assert_eq!(controls.submit(1, 999, Submit::Reset), None);

        controls.note_send_failed(1);
        let status = controls.snapshot(999);
        assert!(!status.pending_no_ack);
        assert_eq!(status.hint, Hint::Cooldown);
        assert!(!status.can_reset);

        assert_eq!(controls.submit(1, 1_009, Submit::Reset), None);
        assert_eq!(
            controls.submit(1, 1_010, Submit::Reset),
            Some(Intent::Reset)
        );

        let status = controls.snapshot(1_010);
        assert!(status.pending_no_ack);
        assert_eq!(status.requested, Some(BASE)); // reset does not mutate draft

        // Stale failure notification cannot corrupt current session hint.
        controls.note_send_failed(2);
        assert!(controls.snapshot(1_010).pending_no_ack);
    }
}
