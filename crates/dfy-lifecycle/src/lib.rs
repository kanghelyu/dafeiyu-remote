// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
//! Encrypted Host profiles. `credential` is an OS secret-store handle, never a passphrase.

use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const PROFILE_VERSION: u32 = 1;
const MAX_PROFILE_BYTES: u64 = 128 * 1024;
const MAX_TEXT_BYTES: usize = 4096;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Persisted launch configuration for a desktop Agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostProfile {
    pub version: u32,
    pub host: String,
    pub port: u16,
    pub monitor: u32,
    pub virtual_displays: u32,
    pub virtual_monitor: u32,
    pub virtual_width: u32,
    pub virtual_height: u32,
    pub virtual_refresh_hz: u32,
    pub virtual_dpi: u32,
    pub virtual_name: String,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub allow_input: bool,
    pub allow_clipboard: bool,
    pub audio_out: bool,
    pub use_relay: bool,
    pub relay_tag: String,
    pub relay_id: String,
    pub relay_config: PathBuf,
    /// Ciphertext or opaque Keychain/secret-tool handle returned by `dfy-secrets`.
    pub credential: String,
}

impl Default for HostProfile {
    fn default() -> Self {
        Self {
            version: PROFILE_VERSION,
            host: "127.0.0.1".into(),
            port: 21116,
            monitor: 0,
            virtual_displays: 0,
            virtual_monitor: 0,
            virtual_width: 1920,
            virtual_height: 1080,
            virtual_refresh_hz: 60,
            virtual_dpi: 96,
            virtual_name: "dfy-virtual".into(),
            fps: 60,
            bitrate_kbps: 8000,
            allow_input: false,
            allow_clipboard: false,
            audio_out: false,
            use_relay: false,
            relay_tag: String::new(),
            relay_id: String::new(),
            relay_config: PathBuf::from("dfy-relay-profiles.toml"),
            credential: String::new(),
        }
    }
}

impl HostProfile {
    /// Reconstruct the validated virtual-display geometry used by the Agent.
    pub fn virtual_spec(&self) -> dfy_vdisplay::VirtualDisplaySpec {
        dfy_vdisplay::VirtualDisplaySpec::new(
            self.virtual_width,
            self.virtual_height,
            self.virtual_refresh_hz,
            self.virtual_dpi,
            &self.virtual_name,
        )
    }

    /// Return a numeric bind address without DNS lookup or lossy formatting.
    pub fn socket_addr(&self) -> Result<std::net::SocketAddr> {
        self.validate()?;
        let ip = self.host.parse().context("Host 地址不是合法 IP")?;
        Ok(std::net::SocketAddr::new(ip, self.port))
    }

    /// Reject corrupt or implausible profiles before any secret store/network access.
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == PROFILE_VERSION,
            "不支持的 Host 档案版本：{}",
            self.version
        );
        ensure!(self.port != 0, "Host UDP 端口不能为 0");
        let ip = self
            .host
            .parse::<std::net::IpAddr>()
            .context("Host 地址必须是 IPv4/IPv6 数字地址")?;
        ensure!(!ip.is_multicast(), "Host 地址不能是多播地址");
        ensure!(self.fps >= 1 && self.fps <= 120, "fps 必须在 1..=120");
        ensure!(
            self.bitrate_kbps >= 100 && self.bitrate_kbps <= 100_000,
            "码率必须在 100..=100000 kbps"
        );
        ensure!(self.virtual_displays <= 16, "虚拟显示数量不能超过 16");
        ensure!(
            self.virtual_displays == 0 || self.virtual_monitor < self.virtual_displays,
            "virtual-monitor 超出虚拟显示范围"
        );
        self.virtual_spec().validate()?;
        bounded_text("credential", &self.credential)?;
        ensure!(
            !self.credential.is_empty(),
            "Host 档案缺少凭据句柄，请重新执行 host save"
        );
        ensure!(
            self.credential.len() >= 16,
            "Host 档案凭据句柄长度非法，请重新执行 host save"
        );
        bounded_path(&self.relay_config)?;
        bounded_text("relay-id", &self.relay_id)?;
        ensure!(
            !self.relay_id.chars().any(char::is_whitespace),
            "中继 ID 不能包含空白"
        );
        if self.use_relay {
            let tag: String = self
                .relay_tag
                .chars()
                .filter(|c| !matches!(c, ':' | '-' | ' ' | '\t'))
                .collect();
            ensure!(
                tag.len() == 32 && tag.bytes().all(|b| b.is_ascii_hexdigit()),
                "中继 tag 必须是 16 字节（32 位 hex）"
            );
            ensure!(!self.relay_id.is_empty(), "使用中继时必须提供中继 ID");
        } else {
            ensure!(self.relay_tag.is_empty(), "未启用中继时 relay-tag 必须为空");
        }
        Ok(())
    }
}

fn bounded_text(name: &str, value: &str) -> Result<()> {
    ensure!(
        value.len() <= MAX_TEXT_BYTES,
        "{name} 超过 {MAX_TEXT_BYTES} 字节上限"
    );
    ensure!(
        !value.chars().any(char::is_control),
        "{name} 不能包含控制字符"
    );
    Ok(())
}

fn bounded_path(value: &Path) -> Result<()> {
    let text = value.to_string_lossy();
    ensure!(text.len() <= MAX_TEXT_BYTES, "中继配置路径过长");
    ensure!(
        !text.chars().any(char::is_control),
        "中继配置路径不能包含控制字符"
    );
    Ok(())
}

/// A complete profile staged beside its destination, but not yet made visible.
///
/// This two-phase API lets callers coordinate an external secret-store update with
/// the atomic profile rename. The temporary file is private and is removed on drop.
pub struct StagedProfile {
    path: PathBuf,
    temp: PathBuf,
    committed: bool,
}

impl StagedProfile {
    /// Rewrite the staged file after an external secret operation has succeeded.
    pub fn update(&self, profile: &HostProfile) -> Result<()> {
        let bytes = profile_bytes(profile)?;
        write_complete_file(&self.temp, &bytes)
    }

    /// Atomically publish the already-synced staged file.
    pub fn commit(mut self) -> Result<()> {
        fs::rename(&self.temp, &self.path)
            .with_context(|| format!("替换 Host 档案失败：{}", self.path.display()))?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for StagedProfile {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_file(&self.temp);
        }
    }
}

/// Validate and write a complete same-directory temporary profile without replacing
/// the destination. Unix files are always mode 0600.
pub fn stage_profile(path: &Path, profile: &HostProfile) -> Result<StagedProfile> {
    let bytes = profile_bytes(profile)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .with_context(|| format!("创建档案目录失败：{}", parent.display()))?;
    let name = path.file_name().context("Host 档案路径缺少文件名")?;
    let temp = parent.join(format!(
        ".{}.{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id(),
        TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&temp)
            .with_context(|| format!("创建临时档案失败：{}", temp.display()))?;
        file.write_all(&bytes).context("写入 Host 档案失败")?;
        file.sync_all().context("同步 Host 档案失败")?;
        drop(file);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temp, fs::Permissions::from_mode(0o600))
                .context("设置档案权限失败")?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result?;
    Ok(StagedProfile {
        path: path.to_path_buf(),
        temp,
        committed: false,
    })
}

/// Validate and atomically replace a profile. Unix files are always mode 0600.
pub fn save_profile(path: &Path, profile: &HostProfile) -> Result<()> {
    stage_profile(path, profile)?.commit()
}

fn profile_bytes(profile: &HostProfile) -> Result<Vec<u8>> {
    profile.validate()?;
    Ok(toml::to_string(profile)
        .context("序列化 Host 档案失败")?
        .into_bytes())
}

fn write_complete_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("打开临时档案失败：{}", path.display()))?;
    file.write_all(bytes).context("写入 Host 档案失败")?;
    file.sync_all().context("同步 Host 档案失败")?;
    Ok(())
}

/// Read a bounded UTF-8 TOML profile and validate it before use.
pub fn load_profile(path: &Path) -> Result<HostProfile> {
    let file =
        File::open(path).with_context(|| format!("打开 Host 档案失败：{}", path.display()))?;
    ensure!(
        file.metadata()?.len() <= MAX_PROFILE_BYTES,
        "Host 档案超过 128 KiB 上限"
    );
    let mut bytes = Vec::new();
    file.take(MAX_PROFILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .context("读取 Host 档案失败")?;
    ensure!(
        bytes.len() as u64 <= MAX_PROFILE_BYTES,
        "Host 档案超过 128 KiB 上限"
    );
    let text = std::str::from_utf8(&bytes).context("Host 档案不是合法 UTF-8")?;
    let profile: HostProfile = toml::from_str(text).context("解析 Host TOML 失败")?;
    profile.validate()?;
    Ok(profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> HostProfile {
        HostProfile {
            credential: "opaque-encrypted-handle".into(),
            ..HostProfile::default()
        }
    }

    #[test]
    fn serialized_profile_contains_no_plaintext_password() {
        let value = profile();
        let text = toml::to_string(&value).unwrap();
        assert!(text.contains("credential = \"opaque-encrypted-handle\""));
        assert!(!text.contains("plaintext-secret"));
        assert!(!text.contains("password"));
        let loaded: HostProfile = toml::from_str(&text).unwrap();
        assert_eq!(loaded, value);
    }

    #[test]
    fn virtual_display_geometry_roundtrips_and_is_validated() {
        let mut value = profile();
        value.virtual_width = 2560;
        value.virtual_height = 1440;
        value.virtual_refresh_hz = 75;
        value.virtual_dpi = 120;
        value.virtual_name = "office-display".into();
        let text = toml::to_string(&value).unwrap();
        let loaded: HostProfile = toml::from_str(&text).unwrap();
        assert_eq!(loaded.virtual_spec(), value.virtual_spec());
        value.virtual_width = 1919;
        assert!(value.validate().is_err());
    }

    #[test]
    fn rejects_bad_address_tag_ranges_and_credentials() {
        let mut value = profile();
        value.host = "example.com".into();
        assert!(value.validate().is_err());
        value = profile();
        value.port = 0;
        assert!(value.validate().is_err());
        value = profile();
        value.use_relay = true;
        assert!(value.validate().is_err());
        value.relay_tag = "00".repeat(16);
        value.relay_id = "home".into();
        assert!(value.validate().is_ok());
        value.relay_tag = "00".repeat(32);
        assert!(value.validate().is_err());
        value = profile();
        value.credential = String::new();
        assert!(value.validate().is_err());
    }

    #[test]
    fn save_is_atomic_and_restrictive() {
        let dir = std::env::temp_dir().join(format!(
            "dfy-lifecycle-test-{}-{}",
            std::process::id(),
            TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("host.toml");
        let value = profile();
        save_profile(&path, &value).unwrap();
        assert_eq!(load_profile(&path).unwrap(), value);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let updated = HostProfile {
            port: 22000,
            ..value
        };
        save_profile(&path, &updated).unwrap();
        assert_eq!(load_profile(&path).unwrap(), updated);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn staged_profile_is_invisible_and_cleaned_up_when_commit_fails() {
        let dir = std::env::temp_dir().join(format!(
            "dfy-lifecycle-staged-{}-{}",
            std::process::id(),
            TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("host.toml");
        fs::create_dir(&path).unwrap();
        let original = profile();
        let staged = stage_profile(&path, &original).unwrap();
        let updated = HostProfile {
            port: 22001,
            ..original
        };
        staged.update(&updated).unwrap();
        assert!(path.is_dir());
        assert!(staged.commit().is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn invalid_and_non_utf8_files_fail() {
        let path =
            std::env::temp_dir().join(format!("dfy-invalid-profile-{}.toml", std::process::id()));
        fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(load_profile(&path).is_err());
        fs::write(&path, "version = 99\n").unwrap();
        assert!(load_profile(&path).is_err());
        let _ = fs::remove_file(path);
        if let Ok(mut value) = HostProfile::default().socket_addr().map(|_| profile()) {
            value.credential = "bad\ncredential".into();
            assert!(value.validate().is_err());
        }
    }
}
