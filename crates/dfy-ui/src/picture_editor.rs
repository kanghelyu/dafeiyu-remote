// crates/dfy-view/src/picture_editor.rs
use crate::session_picture_controls::{
    Config, Edit, Hint, Intent, PictureControls, QualityPreset, Status, Submit,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Field {
    #[default]
    Smooth,
    Standard,
    Sharp,
    Custom,
    Fps,
    BitrateKbps,
    Width,
    Height,
    Apply,
    Reset,
}

impl Field {
    const ORDER: [Self; 10] = [
        Self::Smooth,
        Self::Standard,
        Self::Sharp,
        Self::Custom,
        Self::Fps,
        Self::BitrateKbps,
        Self::Width,
        Self::Height,
        Self::Apply,
        Self::Reset,
    ];

    fn next(self, shift: bool) -> Self {
        let len = Self::ORDER.len();
        let index = Self::ORDER.iter().position(|f| *f == self).unwrap_or(0);
        let next = if shift {
            (index + len - 1) % len
        } else {
            (index + 1) % len
        };
        Self::ORDER[next]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Arrow {
    Up,
    Down,
    Left,
    Right,
}

/// Semantic keys mapped from the existing winit router; no window/input routing here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditorKey {
    Tab { shift: bool },
    Arrow { direction: Arrow, large_step: bool },
    Home,
    End,
    Digit(u8),
    Backspace,
    Enter,
    Escape,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerButton {
    Left,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    fn contains(self, p: Point) -> bool {
        let left = i64::from(self.x);
        let top = i64::from(self.y);
        let right = left + i64::from(self.w);
        let bottom = top + i64::from(self.h);
        let px = i64::from(p.x);
        let py = i64::from(p.y);
        px >= left && px < right && py >= top && py < bottom
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EditorLayout {
    pub smooth: Rect,
    pub standard: Rect,
    pub sharp: Rect,
    pub custom: Rect,
    pub fps: Rect,
    pub bitrate: Rect,
    pub width: Rect,
    pub height: Rect,
    pub apply: Rect,
    pub reset: Rect,
}

impl EditorLayout {
    fn hit(self, p: Point) -> Option<Field> {
        [
            (self.fps, Field::Fps),
            (self.bitrate, Field::BitrateKbps),
            (self.width, Field::Width),
            (self.height, Field::Height),
            (self.smooth, Field::Smooth),
            (self.standard, Field::Standard),
            (self.sharp, Field::Sharp),
            (self.custom, Field::Custom),
            (self.apply, Field::Apply),
            (self.reset, Field::Reset),
        ]
        .into_iter()
        .find_map(|(rect, field)| rect.contains(p).then_some(field))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerEvent {
    Down { point: Point, button: PointerButton },
    Up { point: Point, button: PointerButton },
    Move { point: Point },
    Cancel,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditorEvent {
    Key(EditorKey),
    Pointer(PointerEvent),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditorOutcome {
    Consumed,
    Close,
    Intent(Intent),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditorSnapshot {
    pub status: Status,
    pub focus: Field,
    pub armed: Option<Field>,
}

/// Existing `quality_control_envelope` input shape: all four positive fields,
/// or reset-only. Never mixed zeros, never a partial update claim.
#[allow(dead_code)] // 供外部/后续会话层使用的线格式映射，当前模块内未调用。
pub fn wire_parts(intent: Intent) -> (bool, Option<u32>, Option<u32>, Option<u32>, Option<u32>) {
    match intent {
        Intent::Apply(c) => (
            false,
            Some(c.width),
            Some(c.height),
            Some(c.fps),
            Some(c.kbps),
        ),
        Intent::Reset => (true, None, None, None, None),
    }
}

pub fn hint_text(hint: Hint) -> &'static str {
    match hint {
        Hint::NoSession => "无会话",
        Hint::HostControlDenied => "主机不允许画质控制",
        Hint::WaitingForConfig => "等待 VideoConfig",
        Hint::InvalidDraft => "请求值不完整或超出范围",
        Hint::Cooldown => "上次提交冷却中",
        Hint::PendingNoAck => "已提交；无关联确认",
        Hint::Ready => "可提交",
    }
}

/// Local UI state machine. Uses the session-scoped gate for validation and
/// cooldown; emits wire intents only from explicit Apply/Reset activation.
#[derive(Default)]
pub struct PictureEditor {
    epoch: Option<u64>,
    controls: PictureControls,
    focus: Field,
    armed: Option<Field>,
    replace_on_digit: bool,
}

impl PictureEditor {
    pub fn new() -> Self {
        Self {
            focus: Field::Smooth,
            replace_on_digit: true,
            ..Self::default()
        }
    }

    pub fn start_session(&mut self, epoch: u64, control_allowed: bool) {
        self.epoch = Some(epoch);
        self.controls.start(epoch, control_allowed);
        self.focus = Field::Smooth;
        self.armed = None;
        self.replace_on_digit = true;
    }

    pub fn stop_session(&mut self, epoch: u64) {
        self.controls.stop(epoch);
        if self.epoch == Some(epoch) {
            self.epoch = None;
            self.armed = None;
            self.focus = Field::Smooth;
            self.replace_on_digit = true;
        }
    }

    pub fn set_allowed(&mut self, epoch: u64, allowed: bool) -> bool {
        if self.epoch != Some(epoch) {
            return false;
        }
        self.controls.set_allowed(epoch, allowed);
        true
    }

    /// Read-only stream telemetry replay. `seed_request_if_empty=true` for the
    /// first compatible config in an epoch; later adaptive configs update only
    /// `configured`. This never sends and never re-authorizes.
    pub fn host_config(&mut self, epoch: u64, config: Config, seed_request_if_empty: bool) -> bool {
        if self.epoch != Some(epoch) {
            return false;
        }
        self.controls
            .configure(epoch, config, seed_request_if_empty)
    }

    pub fn select_preset(&mut self, preset: QualityPreset) -> bool {
        let Some(epoch) = self.epoch else {
            return false;
        };
        self.controls.select_preset(epoch, preset)
    }

    /// Measured samples only. Never touches requested or configured.
    #[allow(dead_code)] // 会话层后续接入实测采样；当前 UI 只展示本地统计。
    pub fn observe_stats(&mut self, epoch: u64, fps: u32, kbps: u32) -> bool {
        if self.epoch != Some(epoch) {
            return false;
        }
        self.controls.observe_stats(epoch, fps, kbps)
    }

    pub fn note_send_failed(&mut self, epoch: u64) {
        self.controls.note_send_failed(epoch);
    }

    pub fn snapshot(&self, now_ms: u64) -> EditorSnapshot {
        EditorSnapshot {
            status: self.controls.snapshot(now_ms),
            focus: self.focus,
            armed: self.armed,
        }
    }

    pub fn handle(
        &mut self,
        now_ms: u64,
        layout: EditorLayout,
        event: EditorEvent,
    ) -> EditorOutcome {
        match event {
            EditorEvent::Key(EditorKey::Escape) => {
                self.armed = None;
                EditorOutcome::Close
            }
            EditorEvent::Key(key) => self.on_key(now_ms, key),
            EditorEvent::Pointer(event) => self.on_pointer(now_ms, layout, event),
        }
    }

    fn on_key(&mut self, now_ms: u64, key: EditorKey) -> EditorOutcome {
        match key {
            EditorKey::Tab { shift } => {
                self.focus = self.focus.next(shift);
                self.armed = None;
                self.replace_on_digit = true;
            }
            EditorKey::Enter => match self.focus {
                Field::Apply => return self.submit(now_ms, Submit::Apply),
                Field::Reset => return self.submit(now_ms, Submit::Reset),
                field @ (Field::Smooth | Field::Standard | Field::Sharp | Field::Custom) => {
                    return self.activate(now_ms, field);
                }
                _ => {}
            },
            EditorKey::Arrow {
                direction,
                large_step,
            } => {
                if let Some((current, rules)) = self.current_and_rules(now_ms) {
                    let (min, max, small, big, even) = rules;
                    let step = if large_step { big } else { small };
                    let next = match direction {
                        Arrow::Up | Arrow::Right => step_up(current, step, min, max, even),
                        Arrow::Down | Arrow::Left => step_down(current, step, min, max, even),
                    };
                    self.edit_focused(now_ms, next, true);
                }
            }
            EditorKey::Home => {
                if let Some((_, (min, _, _, _, _))) = self.current_and_rules(now_ms) {
                    self.edit_focused(now_ms, min, true);
                }
            }
            EditorKey::End => {
                if let Some((_, (_, max, _, _, _))) = self.current_and_rules(now_ms) {
                    self.edit_focused(now_ms, max, true);
                }
            }
            EditorKey::Digit(d) if d <= 9 => {
                if let Some(current) = self.current_value(now_ms) {
                    let digit = u32::from(d);
                    let next = if self.replace_on_digit {
                        digit
                    } else {
                        current
                            .checked_mul(10)
                            .and_then(|v| v.checked_add(digit))
                            .unwrap_or(u32::MAX)
                    };
                    self.edit_focused(now_ms, next, false);
                }
            }
            EditorKey::Digit(_) => {}
            EditorKey::Escape => return EditorOutcome::Close,
            EditorKey::Backspace => {
                if let Some(current) = self.current_value(now_ms) {
                    let next = current / 10;
                    self.edit_focused(now_ms, next, next == 0);
                }
            }
        }
        EditorOutcome::Consumed
    }

    fn on_pointer(
        &mut self,
        now_ms: u64,
        layout: EditorLayout,
        event: PointerEvent,
    ) -> EditorOutcome {
        match event {
            PointerEvent::Down { point, button } => {
                self.armed = if button == PointerButton::Left {
                    layout.hit(point)
                } else {
                    None
                };
                if let Some(field) = self.armed {
                    self.focus = field;
                    self.replace_on_digit = true;
                }
            }
            PointerEvent::Up { point, button } => {
                let armed = self.armed.take();
                if button == PointerButton::Left {
                    let hit = layout.hit(point);
                    if armed.is_some() && armed == hit {
                        if let Some(field) = hit {
                            return self.activate(now_ms, field);
                        }
                    }
                }
            }
            PointerEvent::Move { point } => {
                if layout.hit(point) != self.armed {
                    self.armed = None;
                }
            }
            PointerEvent::Cancel => self.armed = None,
        }
        EditorOutcome::Consumed
    }

    fn activate(&mut self, now_ms: u64, field: Field) -> EditorOutcome {
        self.focus = field;
        self.replace_on_digit = true;
        match field {
            Field::Apply => self.submit(now_ms, Submit::Apply),
            Field::Reset => self.submit(now_ms, Submit::Reset),
            Field::Smooth => {
                self.select_preset(QualityPreset::Smooth);
                EditorOutcome::Consumed
            }
            Field::Standard => {
                self.select_preset(QualityPreset::Standard);
                EditorOutcome::Consumed
            }
            Field::Sharp => {
                self.select_preset(QualityPreset::Sharp);
                EditorOutcome::Consumed
            }
            Field::Custom => {
                self.select_preset(QualityPreset::Custom);
                EditorOutcome::Consumed
            }
            _ => EditorOutcome::Consumed,
        }
    }

    fn submit(&mut self, now_ms: u64, submit: Submit) -> EditorOutcome {
        let Some(epoch) = self.epoch else {
            return EditorOutcome::Consumed;
        };
        match self.controls.submit(epoch, now_ms, submit) {
            Some(intent) => EditorOutcome::Intent(intent),
            None => EditorOutcome::Consumed,
        }
    }

    #[allow(clippy::type_complexity)]
    fn current_and_rules(&self, now_ms: u64) -> Option<(u32, (u32, u32, u32, u32, bool))> {
        Some((self.current_value(now_ms)?, self.numeric_rules()?))
    }

    fn current_value(&self, now_ms: u64) -> Option<u32> {
        let config = self.controls.snapshot(now_ms).requested?;
        match self.focus {
            Field::Fps => Some(config.fps),
            Field::BitrateKbps => Some(config.kbps),
            Field::Width => Some(config.width),
            Field::Height => Some(config.height),
            Field::Smooth
            | Field::Standard
            | Field::Sharp
            | Field::Custom
            | Field::Apply
            | Field::Reset => None,
        }
    }

    fn numeric_rules(&self) -> Option<(u32, u32, u32, u32, bool)> {
        match self.focus {
            Field::Fps => Some((1, 120, 1, 10, false)),
            Field::BitrateKbps => Some((100, 100_000, 100, 1_000, false)),
            Field::Width | Field::Height => Some((2, u32::MAX - 1, 2, 32, true)),
            Field::Smooth
            | Field::Standard
            | Field::Sharp
            | Field::Custom
            | Field::Apply
            | Field::Reset => None,
        }
    }

    fn edit_focused(&mut self, now_ms: u64, value: u32, replace_after: bool) -> bool {
        let (Some(epoch), Some(current)) = (self.epoch, self.controls.snapshot(now_ms).requested)
        else {
            return false;
        };

        let edit = match self.focus {
            Field::Fps => Edit::Fps(value),
            Field::BitrateKbps => Edit::BitrateKbps(value),
            Field::Width => Edit::Resolution {
                width: value,
                height: current.height,
            },
            Field::Height => Edit::Resolution {
                width: current.width,
                height: value,
            },
            Field::Smooth
            | Field::Standard
            | Field::Sharp
            | Field::Custom
            | Field::Apply
            | Field::Reset => return false,
        };

        if self.controls.edit(epoch, edit) {
            self.replace_on_digit = replace_after;
            true
        } else {
            false
        }
    }
}

fn step_up(current: u32, step: u32, min: u32, max: u32, even: bool) -> u32 {
    clamp_value(current.saturating_add(step), min, max, even)
}

fn step_down(current: u32, step: u32, min: u32, max: u32, even: bool) -> u32 {
    clamp_value(current.saturating_sub(step), min, max, even)
}

fn clamp_value(mut value: u32, min: u32, max: u32, even: bool) -> u32 {
    if even {
        let min = min + (min & 1);
        let max = max - (max & 1);
        if value & 1 == 1 {
            value = value.saturating_sub(1);
        }
        value.clamp(min, max)
    } else {
        value.clamp(min, max)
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

    const LAYOUT: EditorLayout = EditorLayout {
        smooth: Rect {
            x: 0,
            y: 120,
            w: 100,
            h: 20,
        },
        standard: Rect {
            x: 100,
            y: 120,
            w: 100,
            h: 20,
        },
        sharp: Rect {
            x: 200,
            y: 120,
            w: 100,
            h: 20,
        },
        custom: Rect {
            x: 300,
            y: 120,
            w: 100,
            h: 20,
        },
        fps: Rect {
            x: 0,
            y: 0,
            w: 100,
            h: 20,
        },
        bitrate: Rect {
            x: 0,
            y: 20,
            w: 100,
            h: 20,
        },
        width: Rect {
            x: 0,
            y: 40,
            w: 100,
            h: 20,
        },
        height: Rect {
            x: 0,
            y: 60,
            w: 100,
            h: 20,
        },
        apply: Rect {
            x: 0,
            y: 80,
            w: 100,
            h: 20,
        },
        reset: Rect {
            x: 0,
            y: 100,
            w: 100,
            h: 20,
        },
    };

    fn active() -> PictureEditor {
        let mut editor = PictureEditor::new();
        editor.start_session(1, true);
        tab_to(&mut editor, Field::Fps);
        editor
    }

    fn key_at(editor: &mut PictureEditor, now_ms: u64, key: EditorKey) -> EditorOutcome {
        editor.handle(now_ms, LAYOUT, EditorEvent::Key(key))
    }

    fn key(editor: &mut PictureEditor, key: EditorKey) -> EditorOutcome {
        key_at(editor, 0, key)
    }

    fn tab_to(editor: &mut PictureEditor, field: Field) {
        for _ in 0..12 {
            if editor.snapshot(0).focus == field {
                return;
            }
            assert_eq!(
                key(editor, EditorKey::Tab { shift: false }),
                EditorOutcome::Consumed
            );
        }
        panic!("focus field unreachable");
    }

    fn type_digits(editor: &mut PictureEditor, digits: &str) {
        for byte in digits.bytes() {
            assert_eq!(
                key(editor, EditorKey::Digit(byte - b'0')),
                EditorOutcome::Consumed
            );
        }
    }

    fn center(field: Field) -> Point {
        let rect = match field {
            Field::Smooth => LAYOUT.smooth,
            Field::Standard => LAYOUT.standard,
            Field::Sharp => LAYOUT.sharp,
            Field::Custom => LAYOUT.custom,
            Field::Fps => LAYOUT.fps,
            Field::BitrateKbps => LAYOUT.bitrate,
            Field::Width => LAYOUT.width,
            Field::Height => LAYOUT.height,
            Field::Apply => LAYOUT.apply,
            Field::Reset => LAYOUT.reset,
        };
        Point {
            x: rect.x + (rect.w / 2) as i32,
            y: rect.y + (rect.h / 2) as i32,
        }
    }

    fn click(editor: &mut PictureEditor, field: Field) -> EditorOutcome {
        let point = center(field);
        editor.handle(
            0,
            LAYOUT,
            EditorEvent::Pointer(PointerEvent::Down {
                point,
                button: PointerButton::Left,
            }),
        );
        editor.handle(
            0,
            LAYOUT,
            EditorEvent::Pointer(PointerEvent::Up {
                point,
                button: PointerButton::Left,
            }),
        )
    }

    fn click_at(editor: &mut PictureEditor, field: Field, now_ms: u64) -> EditorOutcome {
        let point = center(field);
        editor.handle(
            now_ms,
            LAYOUT,
            EditorEvent::Pointer(PointerEvent::Down {
                point,
                button: PointerButton::Left,
            }),
        );
        editor.handle(
            now_ms,
            LAYOUT,
            EditorEvent::Pointer(PointerEvent::Up {
                point,
                button: PointerButton::Left,
            }),
        )
    }

    #[test]
    fn preset_custom_apply_reset_and_denied_permission_paths() {
        let mut editor = active();
        assert!(editor.host_config(1, BASE, true));
        assert_eq!(editor.snapshot(0).status.preset, QualityPreset::Standard);

        assert_eq!(click(&mut editor, Field::Smooth), EditorOutcome::Consumed);
        assert_eq!(
            editor.snapshot(0).status.requested,
            Some(Config {
                fps: 30,
                kbps: 4_000,
                ..BASE
            })
        );
        assert_eq!(editor.snapshot(0).status.preset, QualityPreset::Smooth);
        assert!(!editor.snapshot(0).status.pending_no_ack); // choosing a preset never sends

        assert_eq!(click(&mut editor, Field::Custom), EditorOutcome::Consumed);
        assert_eq!(editor.snapshot(0).status.preset, QualityPreset::Custom);
        tab_to(&mut editor, Field::Fps);
        assert_eq!(
            key(
                &mut editor,
                EditorKey::Arrow {
                    direction: Arrow::Up,
                    large_step: false
                }
            ),
            EditorOutcome::Consumed
        );
        assert_eq!(editor.snapshot(0).status.preset, QualityPreset::Custom);
        assert_eq!(
            click(&mut editor, Field::Apply),
            EditorOutcome::Intent(Intent::Apply(Config {
                fps: 31,
                kbps: 4_000,
                ..BASE
            }))
        );

        let draft = editor.snapshot(1_000).status.requested;
        assert_eq!(
            click_at(&mut editor, Field::Reset, 1_000),
            EditorOutcome::Intent(Intent::Reset)
        );
        assert_eq!(editor.snapshot(1_000).status.requested, draft);

        let mut denied = PictureEditor::new();
        denied.start_session(2, false);
        assert!(denied.host_config(2, BASE, true));
        assert_eq!(click(&mut denied, Field::Sharp), EditorOutcome::Consumed);
        assert_eq!(denied.snapshot(0).status.preset, QualityPreset::Standard);
        assert_eq!(denied.snapshot(0).status.requested, Some(BASE));
        assert!(!denied.snapshot(0).status.can_apply);
        assert_eq!(click(&mut denied, Field::Apply), EditorOutcome::Consumed);
    }

    #[test]
    fn custom_fps_30_60_120_apply_full_settings() {
        for fps in [30, 60, 120] {
            let mut editor = active();
            assert!(editor.host_config(1, BASE, true));
            tab_to(&mut editor, Field::Fps);
            type_digits(&mut editor, &fps.to_string());
            assert_eq!(editor.snapshot(0).status.preset, QualityPreset::Custom);
            tab_to(&mut editor, Field::BitrateKbps);
            type_digits(&mut editor, "4000");
            tab_to(&mut editor, Field::Apply);
            let expected = Config {
                fps,
                kbps: 4_000,
                ..BASE
            };
            assert_eq!(
                key(&mut editor, EditorKey::Enter),
                EditorOutcome::Intent(Intent::Apply(expected))
            );
        }
    }

    #[test]
    fn keyboard_enters_presets_before_custom_fields_and_explicit_actions() {
        let mut editor = PictureEditor::new();
        editor.start_session(1, true);
        assert!(editor.host_config(1, BASE, true));
        assert_eq!(editor.snapshot(0).focus, Field::Smooth);
        assert_eq!(key(&mut editor, EditorKey::Enter), EditorOutcome::Consumed);
        assert_eq!(
            editor.snapshot(0).status.requested,
            Some(Config {
                fps: 30,
                kbps: 4_000,
                ..BASE
            })
        );
        assert!(!editor.snapshot(0).status.pending_no_ack);
        assert_eq!(
            key(&mut editor, EditorKey::Tab { shift: false }),
            EditorOutcome::Consumed
        );
        assert_eq!(editor.snapshot(0).focus, Field::Standard);
        assert_eq!(
            key(&mut editor, EditorKey::Tab { shift: false }),
            EditorOutcome::Consumed
        );
        assert_eq!(editor.snapshot(0).focus, Field::Sharp);
        assert_eq!(
            key(&mut editor, EditorKey::Tab { shift: false }),
            EditorOutcome::Consumed
        );
        assert_eq!(editor.snapshot(0).focus, Field::Custom);
        assert_eq!(
            key(&mut editor, EditorKey::Tab { shift: false }),
            EditorOutcome::Consumed
        );
        assert_eq!(editor.snapshot(0).focus, Field::Fps);
        tab_to(&mut editor, Field::Apply);
        assert_eq!(
            key(&mut editor, EditorKey::Enter),
            EditorOutcome::Intent(Intent::Apply(Config {
                fps: 30,
                kbps: 4_000,
                ..BASE
            }))
        );
        tab_to(&mut editor, Field::Reset);
        assert_eq!(
            key_at(&mut editor, 1_000, EditorKey::Enter),
            EditorOutcome::Intent(Intent::Reset)
        );
    }

    #[test]
    fn starts_unknown_and_tab_focus_is_keyboard_first() {
        let mut editor = PictureEditor::new();
        let snapshot = editor.snapshot(0);
        assert_eq!(snapshot.status.hint, Hint::NoSession);
        assert_eq!(snapshot.status.requested, None);
        assert_eq!(snapshot.status.configured, None);
        assert_eq!(snapshot.focus, Field::Smooth);

        editor.start_session(7, true);
        assert_eq!(editor.snapshot(0).status.hint, Hint::WaitingForConfig);
        assert_eq!(
            key(
                &mut editor,
                EditorKey::Arrow {
                    direction: Arrow::Up,
                    large_step: false,
                }
            ),
            EditorOutcome::Consumed
        );
        assert_eq!(editor.snapshot(0).status.requested, None);

        assert_eq!(
            key(&mut editor, EditorKey::Tab { shift: false }),
            EditorOutcome::Consumed
        );
        assert_eq!(editor.snapshot(0).focus, Field::Standard);
        assert_eq!(
            key(&mut editor, EditorKey::Tab { shift: true }),
            EditorOutcome::Consumed
        );
        assert_eq!(editor.snapshot(0).focus, Field::Smooth);

        assert_eq!(key(&mut editor, EditorKey::Escape), EditorOutcome::Close);
    }

    #[test]
    fn keyboard_and_pointer_edit_fields_independently_without_sending_until_enter() {
        let mut editor = active();
        assert!(editor.host_config(1, BASE, true));

        assert_eq!(
            key(
                &mut editor,
                EditorKey::Arrow {
                    direction: Arrow::Up,
                    large_step: false,
                }
            ),
            EditorOutcome::Consumed
        );
        assert_eq!(editor.snapshot(0).status.requested.unwrap().fps, 61);
        type_digits(&mut editor, "90");

        tab_to(&mut editor, Field::BitrateKbps);
        type_digits(&mut editor, "6000");

        tab_to(&mut editor, Field::Width);
        type_digits(&mut editor, "1280");

        assert_eq!(click(&mut editor, Field::Height), EditorOutcome::Consumed);
        type_digits(&mut editor, "720");

        let expected = Config {
            width: 1280,
            height: 720,
            fps: 90,
            kbps: 6_000,
        };
        assert_eq!(editor.snapshot(0).status.requested, Some(expected));
        assert!(!editor.snapshot(0).status.pending_no_ack);

        // Press on Apply, release outside: pointer-safe cancel, no send.
        let apply = center(Field::Apply);
        let outside = Point { x: 9_999, y: 9_999 };
        assert_eq!(
            editor.handle(
                1_000,
                LAYOUT,
                EditorEvent::Pointer(PointerEvent::Down {
                    point: apply,
                    button: PointerButton::Left,
                })
            ),
            EditorOutcome::Consumed
        );
        assert_eq!(
            editor.handle(
                1_000,
                LAYOUT,
                EditorEvent::Pointer(PointerEvent::Up {
                    point: outside,
                    button: PointerButton::Left,
                })
            ),
            EditorOutcome::Consumed
        );
        assert!(!editor.snapshot(1_000).status.pending_no_ack);

        assert_eq!(
            key_at(&mut editor, 1_000, EditorKey::Enter),
            EditorOutcome::Intent(Intent::Apply(expected))
        );
    }

    #[test]
    fn extremes_are_exact_and_mixed_zero_apply_is_rejected() {
        let mut editor = active();
        assert!(editor.host_config(1, BASE, true));

        type_digits(&mut editor, "120");
        tab_to(&mut editor, Field::BitrateKbps);
        type_digits(&mut editor, "100000");
        tab_to(&mut editor, Field::Width);
        type_digits(&mut editor, "3840");
        tab_to(&mut editor, Field::Height);
        type_digits(&mut editor, "2160");
        tab_to(&mut editor, Field::Apply);

        let extreme = Config {
            width: 3_840,
            height: 2_160,
            fps: 120,
            kbps: 100_000,
        };
        assert_eq!(
            key_at(&mut editor, 0, EditorKey::Enter),
            EditorOutcome::Intent(Intent::Apply(extreme))
        );
        assert_eq!(
            wire_parts(Intent::Apply(extreme)),
            (false, Some(3_840), Some(2_160), Some(120), Some(100_000))
        );

        tab_to(&mut editor, Field::Fps);
        for _ in 0..3 {
            assert_eq!(
                key_at(&mut editor, 1_000, EditorKey::Backspace),
                EditorOutcome::Consumed
            );
        }
        assert_eq!(editor.snapshot(1_000).status.hint, Hint::InvalidDraft);

        tab_to(&mut editor, Field::Apply);
        assert_eq!(
            key_at(&mut editor, 1_000, EditorKey::Enter),
            EditorOutcome::Consumed
        );
        assert_eq!(wire_parts(Intent::Reset), (true, None, None, None, None));
    }

    #[test]
    fn adaptive_and_measured_updates_never_replace_draft_or_fake_an_ack() {
        let mut editor = active();
        assert!(editor.host_config(1, BASE, true));

        type_digits(&mut editor, "90");
        tab_to(&mut editor, Field::BitrateKbps);
        type_digits(&mut editor, "6000");
        tab_to(&mut editor, Field::Apply);

        let requested = Config {
            fps: 90,
            kbps: 6_000,
            ..BASE
        };
        assert_eq!(
            key_at(&mut editor, 0, EditorKey::Enter),
            EditorOutcome::Intent(Intent::Apply(requested))
        );

        let adapted = Config {
            fps: 20,
            kbps: 1_500,
            ..BASE
        };
        assert!(editor.host_config(1, adapted, false));
        assert!(editor.observe_stats(1, 18, 1_200));

        let snapshot = editor.snapshot(1_000);
        assert_eq!(snapshot.status.requested, Some(requested));
        assert_eq!(snapshot.status.configured, Some(adapted));
        assert_eq!(snapshot.status.observed.fps, Some(18));
        assert_eq!(snapshot.status.observed.kbps, Some(1_200));
        assert!(snapshot.status.pending_no_ack);
        assert_eq!(snapshot.status.hint, Hint::PendingNoAck);
        assert!(snapshot.status.can_apply);
    }

    #[test]
    fn cooldown_failure_reset_reconnect_and_close_are_session_scoped() {
        let mut editor = active();
        assert!(editor.host_config(1, BASE, true));
        tab_to(&mut editor, Field::Apply);

        assert_eq!(
            key_at(&mut editor, 10, EditorKey::Enter),
            EditorOutcome::Intent(Intent::Apply(BASE))
        );
        assert_eq!(
            key_at(&mut editor, 10, EditorKey::Enter),
            EditorOutcome::Consumed
        );

        tab_to(&mut editor, Field::Reset);
        assert_eq!(
            key_at(&mut editor, 999, EditorKey::Enter),
            EditorOutcome::Consumed
        );
        editor.note_send_failed(1);
        let snapshot = editor.snapshot(999);
        assert!(!snapshot.status.pending_no_ack);
        assert_eq!(snapshot.status.hint, Hint::Cooldown);

        assert_eq!(
            key_at(&mut editor, 1_009, EditorKey::Enter),
            EditorOutcome::Consumed
        );
        assert_eq!(
            key_at(&mut editor, 1_010, EditorKey::Enter),
            EditorOutcome::Intent(Intent::Reset)
        );
        assert_eq!(editor.snapshot(1_010).status.requested, Some(BASE));

        editor.stop_session(1);
        assert_eq!(editor.snapshot(1_010).status.hint, Hint::NoSession);
        assert!(!editor.host_config(1, BASE, true));
        assert!(!editor.observe_stats(1, 30, 3_000));

        editor.start_session(2, true);
        let snapshot = editor.snapshot(0);
        assert_eq!(snapshot.status.hint, Hint::WaitingForConfig);
        assert_eq!(snapshot.status.requested, None);
        assert_eq!(snapshot.status.configured, None);
        assert!(!snapshot.status.pending_no_ack);

        assert!(editor.host_config(2, BASE, true));
        tab_to(&mut editor, Field::Apply);
        assert_eq!(
            key_at(&mut editor, 0, EditorKey::Enter),
            EditorOutcome::Intent(Intent::Apply(BASE))
        );

        assert_eq!(
            key_at(&mut editor, 0, EditorKey::Escape),
            EditorOutcome::Close
        );
    }
}
