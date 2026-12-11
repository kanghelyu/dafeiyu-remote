// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// Copyright (c) 2026 Dafeiyu Remote contributors

//! Android 查看端剪贴板后端（v1 只同步文本，1 MiB 上限、128 KiB 分块）。
//!
//! 真正的系统剪贴板读写发生在 Kotlin：本模块只持有
//! 1. 「Kotlin 上报的本地剪贴板文本」——由 [`AndroidClipboardState::set_local_text`] 更新；
//! 2. 「远端要求写回的文本」——由 [`ClipboardBackend::write`] 放入待写槽，
//!    由控制器取出后通过 JNI 回调交给 Kotlin。
//!
//! 协议状态机（清单 / 按需拉取 / 去重 / 自激抑制）由 `dfy_clipboard::ClipboardSync` 驱动，
//! 与桌面查看端完全一致。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;

use dfy_clipboard::{ClipFormat, ClipKind, ClipboardBackend, DataBlock, FormatList};

/// 本地剪贴板轮询间隔，与桌面查看端走同一条时序（避免过度唤醒）。
pub const CLIPBOARD_POLL: Duration = Duration::from_millis(500);

/// Android 只有一个文本格式；id 取 1（与桌面端格式 id 空间不冲突，格式以名字识别）。
pub const ANDROID_TEXT_FORMAT_ID: u32 = 1;

/// 与 `dfy-clipboard` 的文本格式名保持一致，`kind_from_name` 会映射为 [`ClipKind::Text`]。
pub const ANDROID_TEXT_FORMAT_NAME: &str = "CF_UNICODETEXT";

/// 查看端剪贴板状态：本地文本、序列号、待写回文本。
#[derive(Default)]
pub struct AndroidClipboardState {
    text: Mutex<String>,
    sequence: AtomicU64,
    pending: Mutex<Option<String>>,
}

impl AndroidClipboardState {
    /// Kotlin 读取系统剪贴板后上报文本；内容未变时返回 `false` 且不递增序列号。
    pub fn set_local_text(&self, text: String) -> bool {
        let mut current = self
            .text
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *current == text {
            return false;
        }
        *current = text;
        drop(current);
        self.sequence.fetch_add(1, Ordering::Release);
        true
    }

    /// 显式点击「发送手机剪贴板」时使用：即使文本与当前一致也递增序列号，
    /// 让对端重新拉取（否则重复发送同一段文本不会产生任何效果）。
    pub fn force_local_text(&self, text: String) {
        let mut current = self
            .text
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *current = text;
        drop(current);
        self.sequence.fetch_add(1, Ordering::Release);
    }

    /// 会话结束时清空本地文本，避免下一次会话把上一次的内容当成本地变化广播出去。
    pub fn clear(&self) {
        let mut current = self
            .text
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if current.is_empty() {
            return;
        }
        current.clear();
        drop(current);
        self.sequence.fetch_add(1, Ordering::Release);
    }

    /// 取出待写回系统剪贴板的文本（写入成功由 Kotlin 侧保证，见 `ViewerActivity`）。
    pub fn take_pending_text(&self) -> Option<String> {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }

    fn text_bytes(&self) -> Vec<u8> {
        self.text
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
            .into_bytes()
    }
}

/// 以 [`AndroidClipboardState`] 为存储的剪贴板后端。
pub struct AndroidClipboardBackend {
    state: Arc<AndroidClipboardState>,
}

impl AndroidClipboardBackend {
    pub fn new(state: Arc<AndroidClipboardState>) -> Self {
        Self { state }
    }
}

impl ClipboardBackend for AndroidClipboardBackend {
    fn sequence(&self) -> Result<u64> {
        Ok(self.state.sequence.load(Ordering::Acquire))
    }

    fn list_formats(&self) -> Result<FormatList> {
        let text = self.state.text_bytes();
        let formats = if text.is_empty() {
            Vec::new()
        } else {
            vec![ClipFormat {
                id: ANDROID_TEXT_FORMAT_ID,
                name: ANDROID_TEXT_FORMAT_NAME.to_string(),
                kind: ClipKind::Text,
            }]
        };
        Ok(FormatList {
            sequence: self.sequence()?,
            formats,
        })
    }

    fn read_block(&self, format_id: u32, offset: u64, max: usize) -> Result<DataBlock> {
        let bytes = self.state.text_bytes();
        let total_len = bytes.len() as u64;
        let start = usize::try_from(offset)
            .unwrap_or(usize::MAX)
            .min(bytes.len());
        let end = if max == 0 {
            start
        } else {
            start.saturating_add(max).min(bytes.len())
        };
        Ok(DataBlock {
            id: format_id,
            total_len,
            offset,
            block: bytes[start..end].to_vec(),
        })
    }

    fn write(&mut self, kind: &ClipKind, bytes: &[u8], _files: &[PathBuf]) -> Result<()> {
        // v1 的 Android 查看端只接文本；HTML/PNG/文件列表对手机没有可落地的目标。
        if !matches!(kind, ClipKind::Text) {
            return Ok(());
        }
        if bytes.is_empty() {
            return Ok(());
        }
        let text = String::from_utf8_lossy(bytes).into_owned();
        *self
            .state
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(text.clone());
        // 记下写回后的序列号，供 `ClipboardSync` 的自激抑制使用：Kotlin 应用后
        // 再上报同一文本时不会形成回环。
        if self.state.set_local_text(text) {
            tracing::debug!("Android 剪贴板：远端文本已排入待写回队列");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_text_bumps_sequence_only_on_change() {
        let state = AndroidClipboardState::default();
        assert!(state.set_local_text("hello".into()));
        let second = state.sequence();
        assert!(!state.set_local_text("hello".into()));
        assert_eq!(state.sequence(), second);
        assert!(state.set_local_text("world".into()));
        assert!(state.sequence() > second);
    }

    #[test]
    fn list_formats_is_empty_until_text_arrives() {
        let state = Arc::new(AndroidClipboardState::default());
        let mut backend = AndroidClipboardBackend::new(Arc::clone(&state));
        assert!(backend.list_formats().unwrap().formats.is_empty());
        state.set_local_text("你好，剪贴板".into());
        let list = backend.list_formats().unwrap();
        assert_eq!(list.formats.len(), 1);
        assert_eq!(list.formats[0].name, ANDROID_TEXT_FORMAT_NAME);
        assert_eq!(list.formats[0].id, ANDROID_TEXT_FORMAT_ID);
        assert_eq!(list.formats[0].kind, ClipKind::Text);

        let size = backend.read_block(ANDROID_TEXT_FORMAT_ID, 0, 0).unwrap();
        assert_eq!(size.total_len, "你好，剪贴板".len() as u64);
        assert!(size.block.is_empty());

        let block = backend
            .read_block(ANDROID_TEXT_FORMAT_ID, 0, 4)
            .unwrap();
        assert_eq!(block.block.len(), 4);
        assert_eq!(block.total_len, "你好，剪贴板".len() as u64);

        let tail = backend
            .read_block(ANDROID_TEXT_FORMAT_ID, block.block.len() as u64, usize::MAX)
            .unwrap();
        assert_eq!(tail.block.len(), "你好，剪贴板".len() - 4);
    }

    #[test]
    fn write_text_queues_pending_copy_and_ignores_other_kinds() {
        let state = Arc::new(AndroidClipboardState::default());
        let mut backend = AndroidClipboardBackend::new(Arc::clone(&state));
        backend
            .write(&ClipKind::Text, "来自桌面".as_bytes(), &[])
            .unwrap();
        assert_eq!(state.take_pending_text().as_deref(), Some("来自桌面"));
        assert!(state.take_pending_text().is_none());

        backend.write(&ClipKind::Png, &[1, 2, 3], &[]).unwrap();
        assert!(state.take_pending_text().is_none());
        assert!(backend.list_formats().unwrap().formats.is_empty());
    }

    #[test]
    fn clear_removes_local_text_and_bumps_sequence() {
        let state = Arc::new(AndroidClipboardState::default());
        state.set_local_text("x".into());
        let before = state.sequence();
        state.clear();
        let backend = AndroidClipboardBackend::new(Arc::clone(&state));
        assert!(backend.list_formats().unwrap().formats.is_empty());
        assert!(state.sequence() > before);
    }
}
