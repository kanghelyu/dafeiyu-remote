// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::fs;
use std::io::{self, BufRead, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::Child;
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use clap::Parser;
use dfy_relay::{bind_relay_socket_with, RelayClientConfig, RelaySocketOptions, Role};
use dfy_relay_profiles::{
    HealthStatus, RelayProfile, RelayProfileStore, SelectionStrategy, TlsMode,
};
use dfy_vdisplay::{
    capability, create_backend, VirtualDisplayBackend, VirtualDisplayInfo, VirtualDisplaySpec,
};
use eframe::egui::{
    self, CentralPanel, Color32, FontDefinitions, FontFamily, FontId, IconData, Margin, RichText,
    Rounding, ScrollArea, Stroke, TextStyle, Vec2,
};
use rand::{distributions::Alphanumeric, Rng, RngCore};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

mod process_command;
#[cfg(windows)]
mod windows_spawn;
use process_command::DfyCommand;

#[cfg(windows)]
type ManagedProcess = windows_spawn::Child;
#[cfg(not(windows))]
type ManagedProcess = Child;

const APP_TITLE: &str = "大肥鱼远程";

const DEFAULT_PORT: u16 = 21116;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const COLOR_BG: Color32 = Color32::from_rgb(5, 16, 66);
const COLOR_SIDEBAR: Color32 = Color32::from_rgb(7, 23, 88);
const COLOR_HEADER: Color32 = Color32::from_rgb(6, 20, 80);
const COLOR_SURFACE: Color32 = Color32::from_rgb(13, 37, 119);
const COLOR_SURFACE_RAISED: Color32 = Color32::from_rgb(20, 50, 139);
const COLOR_BORDER: Color32 = Color32::from_rgb(50, 76, 155);
const COLOR_TEXT: Color32 = Color32::from_rgb(250, 242, 223);
const COLOR_MUTED: Color32 = Color32::from_rgb(180, 193, 222);
const COLOR_FAINT: Color32 = Color32::from_rgb(127, 148, 193);
const COLOR_ACCENT: Color32 = Color32::from_rgb(252, 115, 0);
const COLOR_ACCENT_SOFT: Color32 = Color32::from_rgb(78, 43, 23);
const COLOR_ACCENT_INK: Color32 = Color32::from_rgb(255, 250, 240);
const COLOR_BLUE: Color32 = Color32::from_rgb(112, 174, 255);
const COLOR_SUCCESS: Color32 = Color32::from_rgb(121, 247, 179);
const COLOR_WARNING: Color32 = Color32::from_rgb(242, 189, 104);
const COLOR_DANGER: Color32 = Color32::from_rgb(255, 130, 124);
const COLOR_DANGER_SOFT: Color32 = Color32::from_rgb(58, 31, 39);
const CONTENT_MAX_WIDTH: f32 = 1080.0;

#[derive(Debug, Parser)]
#[command(name = "dfy-manager", version, about = "大肥鱼远程桌面管理端")]
struct Args {
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
    #[arg(long, value_name = "FILE")]
    devices: Option<PathBuf>,
    #[arg(long, value_name = "FILE")]
    dfy: Option<PathBuf>,
    #[arg(long, value_name = "TAB")]
    tab: Option<String>,
    #[arg(long, value_name = "FILE")]
    font: Option<PathBuf>,
    /// 无界面后台被控端模式：读取保存的 Host 配置并直接启动 `dfy agent`。
    /// 登录项（LaunchAgent/计划任务）用这个模式运行应用包内的主程序，
    /// 让被控端继承应用包的权限（macOS 的屏幕录制/辅助功能），与 UU 远程做法一致。
    #[arg(long, value_name = "FILE")]
    host_only: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Devices,
    Agent,
    Relays,
    Displays,
    Diagnostics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusTone {
    Neutral,
    Success,
    Error,
    Progress,
}

impl Page {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "devices" | "device" | "d" => Some(Self::Devices),
            "agent" | "allow" | "a" => Some(Self::Agent),
            "relays" | "relay" | "r" => Some(Self::Relays),
            "displays" | "display" | "v" => Some(Self::Displays),
            "diagnostics" | "diagnostic" | "g" => Some(Self::Diagnostics),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Devices => "设备",
            Self::Agent => "被控端",
            Self::Relays => "中继",
            Self::Displays => "虚拟显示",
            Self::Diagnostics => "诊断",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Devices => "▣",
            Self::Agent => "◉",
            Self::Relays => "⇄",
            Self::Displays => "▤",
            Self::Diagnostics => "✓",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DeviceEntry {
    pub id: String,
    pub name: String,
    pub addr: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub use_relay: bool,
    #[serde(default)]
    pub relay_tag: String,
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default)]
    pub last_used_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

impl DeviceEntry {
    fn new(name: String, addr: String) -> Self {
        Self {
            id: format!("device-{}-{}", now_ms(), random_suffix(6)),
            name,
            addr,
            favorite: false,
            use_relay: false,
            relay_tag: String::new(),
            fingerprint: String::new(),
            last_used_ms: 0,
            credential: None,
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct DeviceBookFile {
    #[serde(default = "one")]
    version: u32,
    #[serde(default)]
    devices: Vec<DeviceEntry>,
}

fn one() -> u32 {
    1
}

#[derive(Debug, Clone)]
struct DeviceBook {
    path: PathBuf,
    devices: Vec<DeviceEntry>,
}

impl DeviceBook {
    fn load(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        if !path.exists() {
            return Ok(Self {
                path,
                devices: Vec::new(),
            });
        }
        let text = fs::read_to_string(&path)
            .with_context(|| format!("读取设备列表失败：{}", path.display()))?;
        let file: DeviceBookFile = toml::from_str(&text)
            .with_context(|| format!("解析设备列表失败：{}", path.display()))?;
        if file.version != 1 {
            bail!("不支持的设备列表版本 {}", file.version);
        }
        let mut book = Self {
            path,
            devices: file.devices,
        };
        book.sort();
        Ok(book)
    }

    fn get(&self, id: &str) -> Option<&DeviceEntry> {
        self.devices.iter().find(|entry| entry.id == id)
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut DeviceEntry> {
        self.devices.iter_mut().find(|entry| entry.id == id)
    }

    fn matching_connection(
        &self,
        addr: &str,
        use_relay: bool,
        relay_tag: &str,
    ) -> Option<&DeviceEntry> {
        self.devices.iter().find(|entry| {
            entry.addr == addr
                && entry.use_relay == use_relay
                && (!use_relay || entry.relay_tag.eq_ignore_ascii_case(relay_tag))
        })
    }

    fn upsert(&mut self, entry: DeviceEntry) {
        if let Some(current) = self.devices.iter_mut().find(|item| item.id == entry.id) {
            *current = entry;
        } else {
            self.devices.push(entry);
        }
        self.sort();
    }

    fn remove(&mut self, id: &str) -> Result<()> {
        let index = self
            .devices
            .iter()
            .position(|entry| entry.id == id)
            .with_context(|| format!("找不到设备：{id}"))?;
        self.devices.remove(index);
        Ok(())
    }

    fn touch(&mut self, id: &str) -> Result<()> {
        let entry = self
            .devices
            .iter_mut()
            .find(|entry| entry.id == id)
            .with_context(|| format!("找不到设备：{id}"))?;
        entry.last_used_ms = now_ms();
        self.sort();
        Ok(())
    }

    fn sort(&mut self) {
        self.devices.sort_by(|a, b| {
            b.favorite
                .cmp(&a.favorite)
                .then(b.last_used_ms.cmp(&a.last_used_ms))
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then(a.id.cmp(&b.id))
        });
    }

    fn save(&self) -> Result<()> {
        let file = DeviceBookFile {
            version: 1,
            devices: self.devices.clone(),
        };
        let text = toml::to_string_pretty(&file).context("序列化设备列表失败")?;
        atomic_write(&self.path, text.as_bytes())
    }
}

const DEVICE_SECRET_SERVICE: &str = "remote.dafeiyu.devices";

fn protect_device_password(id: &str, password: &str) -> Result<String> {
    dfy_secrets::protect(DEVICE_SECRET_SERVICE, id, password.as_bytes())
        .context("无法使用系统安全存储保存会话口令")
}

fn load_device_password(entry: &DeviceEntry) -> Result<Zeroizing<String>> {
    let protected = entry
        .credential
        .as_deref()
        .context("此设备尚未保存会话口令")?;
    let bytes = Zeroizing::new(
        dfy_secrets::unprotect(DEVICE_SECRET_SERVICE, &entry.id, protected)
            .context("无法从系统安全存储读取会话口令；请重新输入并保存")?,
    );
    let password = String::from_utf8(bytes.to_vec()).context("系统安全存储中的会话口令格式无效")?;
    validate_password(&password)?;
    Ok(Zeroizing::new(password))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .with_context(|| format!("创建配置目录失败：{}", parent.display()))?;
    let temp = path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&temp, bytes).with_context(|| format!("写入临时配置失败：{}", temp.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temp, fs::Permissions::from_mode(0o600))
            .with_context(|| format!("设置配置权限失败：{}", temp.display()))?;
    }
    fs::rename(&temp, path)
        .with_context(|| format!("替换配置失败：{} -> {}", temp.display(), path.display()))?;
    Ok(())
}

struct Secret(String);

impl Clone for Secret {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl Secret {
    fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    fn get(&self) -> &str {
        &self.0
    }

    fn get_mut(&mut self) -> &mut String {
        &mut self.0
    }

    fn clear(&mut self) {
        self.0.zeroize();
        self.0.clear();
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

#[derive(Clone)]
struct ViewerRequest {
    label: String,
    addr: String,
    use_relay: bool,
    relay_tag: String,
    fingerprint: String,
    clipboard: bool,
    request_control: bool,
    device_id: Option<String>,
}

struct ConnectForm {
    name: String,
    addr: String,
    password: Secret,
    use_relay: bool,
    relay_tag: String,
    fingerprint: String,
    clipboard: bool,
    request_control: bool,
    show_password: bool,
    remember_password: bool,
}

impl ConnectForm {
    fn take_control_request(&mut self) -> bool {
        std::mem::take(&mut self.request_control)
    }

    fn take_clipboard_request(&mut self) -> bool {
        std::mem::take(&mut self.clipboard)
    }
}

impl Default for ConnectForm {
    fn default() -> Self {
        Self {
            name: String::new(),
            addr: String::new(),
            password: Secret::default(),
            use_relay: false,
            relay_tag: String::new(),
            fingerprint: String::new(),
            clipboard: false,
            request_control: false,
            show_password: false,
            remember_password: true,
        }
    }
}

impl Default for Secret {
    fn default() -> Self {
        Self::new(String::new())
    }
}

struct AgentForm {
    host: String,
    port: String,
    password: Secret,
    show_password: bool,
    allow_input: bool,
    allow_clipboard: bool,
    audio_out: bool,
    use_relay: bool,
    relay_tag: String,
    virtual_displays: u32,
    virtual_monitor: u32,
    virtual_spec: VirtualDisplaySpec,
}

impl Default for AgentForm {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".into(),
            port: DEFAULT_PORT.to_string(),
            password: Secret::new(generate_password()),
            show_password: true,
            allow_input: true,
            allow_clipboard: true,
            audio_out: false,
            use_relay: false,
            relay_tag: String::new(),
            virtual_displays: 0,
            virtual_monitor: 0,
            virtual_spec: VirtualDisplaySpec::hd_1080p(),
        }
    }
}

#[derive(Default)]
struct DeviceForm {
    id: Option<String>,
    name: String,
    addr: String,
    favorite: bool,
    use_relay: bool,
    relay_tag: String,
    fingerprint: String,
    password: Secret,
    remember_password: bool,
}

impl DeviceForm {
    fn from_entry(entry: &DeviceEntry) -> Self {
        Self {
            id: Some(entry.id.clone()),
            name: entry.name.clone(),
            addr: entry.addr.clone(),
            favorite: entry.favorite,
            use_relay: entry.use_relay,
            relay_tag: entry.relay_tag.clone(),
            fingerprint: entry.fingerprint.clone(),
            password: Secret::default(),
            remember_password: entry.credential.is_some(),
        }
    }
}

struct RelayForm {
    id: Option<String>,
    profile_id: String,
    name: String,
    host: String,
    port: String,
    key: Secret,
    region: String,
    priority: String,
    preferred: bool,
    tls: TlsMode,
}

impl Default for RelayForm {
    fn default() -> Self {
        Self {
            id: None,
            profile_id: String::new(),
            name: String::new(),
            host: String::new(),
            port: "21117".into(),
            key: Secret::default(),
            region: String::new(),
            priority: "100".into(),
            preferred: false,
            tls: TlsMode::Auto,
        }
    }
}

impl RelayForm {
    fn from_profile(profile: &RelayProfile) -> Self {
        Self {
            id: Some(profile.id.clone()),
            profile_id: profile.id.clone(),
            name: profile.name.clone(),
            host: profile.host.clone(),
            port: profile.port.to_string(),
            key: Secret::default(),
            region: profile.region.clone().unwrap_or_default(),
            priority: profile.priority.to_string(),
            preferred: profile.preferred,
            tls: profile.tls,
        }
    }
}

struct DisplayDraft {
    width: String,
    height: String,
    refresh: String,
    dpi: String,
    name: String,
}

impl Default for DisplayDraft {
    fn default() -> Self {
        Self {
            width: "1920".into(),
            height: "1080".into(),
            refresh: "60".into(),
            dpi: "96".into(),
            name: "dfy-virtual".into(),
        }
    }
}

impl DisplayDraft {
    fn spec(&self) -> Result<VirtualDisplaySpec> {
        let spec = VirtualDisplaySpec::new(
            self.width.trim().parse().context("宽度必须是整数")?,
            self.height.trim().parse().context("高度必须是整数")?,
            self.refresh.trim().parse().context("刷新率必须是整数")?,
            self.dpi.trim().parse().context("DPI 必须是整数")?,
            self.name.trim(),
        );
        spec.validate()?;
        Ok(spec)
    }

    fn spec_for_update(
        &self,
        current: &VirtualDisplaySpec,
        dynamic_modes: bool,
    ) -> Result<VirtualDisplaySpec> {
        let mut spec = if dynamic_modes {
            self.spec()?
        } else {
            VirtualDisplaySpec::new(
                self.width.trim().parse().context("宽度必须是整数")?,
                self.height.trim().parse().context("高度必须是整数")?,
                current.refresh_hz,
                current.dpi,
                &current.name_hint,
            )
        };
        spec.validate()?;
        spec.name_hint.clone_from(&current.name_hint);
        Ok(spec)
    }
}

#[derive(Debug, Clone)]
struct Diagnostic {
    name: String,
    ok: bool,
    detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DisplayAction {
    Create,
    Update,
    Destroy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostActionKind {
    Refresh,
    Start,
    Stop,
    Startup,
}

struct HostStartOptions {
    request: AgentRequest,
    password: Secret,
    relay_config: PathBuf,
    relay_id: Option<String>,
}

enum HostOperation {
    Refresh,
    Start(HostStartOptions),
    Stop,
    Startup {
        enabled: bool,
        options: Option<HostStartOptions>,
    },
}

#[derive(Default)]
struct HostStatusSnapshot {
    running: bool,
    startup_registered: bool,
}

type HostOperationResult = (
    HostStatusSnapshot,
    Option<(dfy_lifecycle::HostProfile, Secret)>,
);

enum ManagerEvent {
    HostDone {
        action: HostActionKind,
        result: Result<HostOperationResult, String>,
    },
    RelayHealth {
        id: String,
        health: HealthStatus,
    },
    Displays(Result<Vec<VirtualDisplayInfo>, String>),
    DisplayDone {
        action: DisplayAction,
        result: Result<(), String>,
    },
    ChildOutput {
        id: u64,
        line: String,
    },
}

#[derive(Debug, Clone)]
enum ChildKind {
    Viewer { device_id: Option<String> },
    Agent,
}

const VIEWER_CLOSE_GRACE: Duration = Duration::from_secs(3);
const VIEWER_CLOSE_FRAME: u8 = 0x01;

/// 只有 Windows 的私有关闭通道（`--manager-close-channel`）需要这两个参数。
#[cfg(windows)]
fn add_manager_viewer_lifetime_args(command: &mut DfyCommand) {
    command.args(["--manager-close-channel", "--until-closed"]);
}

#[derive(Debug, Default, Clone, Copy)]
struct ChildStopLifecycle {
    requested_at: Option<Instant>,
    force_sent: bool,
    exited: bool,
}

impl ChildStopLifecycle {
    fn request(&mut self, now: Instant) -> bool {
        if self.requested_at.is_some() || self.exited {
            return false;
        }
        self.requested_at = Some(now);
        true
    }

    fn is_closing(self) -> bool {
        self.requested_at.is_some() && !self.exited
    }

    fn force_due(self, now: Instant) -> bool {
        !self.exited
            && !self.force_sent
            && self
                .requested_at
                .is_some_and(|started| now.saturating_duration_since(started) >= VIEWER_CLOSE_GRACE)
    }

    fn mark_force_sent(&mut self) {
        self.force_sent = true;
    }

    fn mark_exited(&mut self) {
        self.exited = true;
    }
}

fn write_viewer_close_request(writer: &mut impl Write) -> io::Result<()> {
    writer.write_all(&[VIEWER_CLOSE_FRAME])?;
    writer.flush()
}

struct ManagedChild {
    id: u64,
    child: ManagedProcess,
    kind: ChildKind,
    label: String,
    last_output: String,
    close_request: Option<fs::File>,
    stop: ChildStopLifecycle,
}

#[derive(Clone)]
enum ConfirmAction {
    DeleteDevice(String),
    DeleteRelay(String),
    DestroyDisplay(u32),
}

struct ConfirmState {
    title: String,
    message: String,
    action: ConfirmAction,
}

struct ConnectDeviceModal {
    device_id: String,
    name: String,
    addr: String,
    password: Secret,
    request_control: bool,
    clipboard: bool,
    show_password: bool,
    remember_password: bool,
    focus_requested: bool,
}

enum Modal {
    None,
    Device(DeviceForm),
    ConnectDevice(ConnectDeviceModal),
    Relay(RelayForm),
    Confirm(ConfirmState),
}

/// 「系统权限」卡片读取到的一份权限快照（macOS）。
#[derive(Debug, Clone)]
struct PermissionSnapshot {
    screen_capture: String,
    input_injection: String,
    all_granted: bool,
}

impl PermissionSnapshot {
    fn from_json(text: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(text.trim()).ok()?;
        Some(Self {
            screen_capture: value.get("screen_capture")?.as_str()?.to_owned(),
            input_injection: value.get("input_injection")?.as_str()?.to_owned(),
            all_granted: value.get("all_granted")?.as_bool()?,
        })
    }

    fn label(value: &str) -> &'static str {
        match value {
            "granted" => "已授权",
            "missing" => "未授权",
            _ => "无需授权",
        }
    }

    fn tone(value: &str) -> StatusPill {
        match value {
            "granted" => StatusPill::Success,
            "missing" => StatusPill::Danger,
            _ => StatusPill::Neutral,
        }
    }
}

struct ManagerApp {
    page: Page,
    store: RelayProfileStore,
    book: DeviceBook,
    store_error: Option<String>,
    book_error: Option<String>,
    dfy_path: PathBuf,
    host_profile: PathBuf,
    background_running: bool,
    startup_enabled: bool,
    permissions: Option<PermissionSnapshot>,
    permissions_note: String,
    permissions_attempted: bool,
    host_busy: bool,
    local_ip: String,
    local_ipv6: Option<String>,
    brand_icon: Option<egui::TextureHandle>,
    connect: ConnectForm,
    agent: AgentForm,
    search: String,
    display_draft: DisplayDraft,
    display_backend: Option<Arc<dyn VirtualDisplayBackend>>,
    displays: Vec<VirtualDisplayInfo>,
    display_busy: bool,
    display_error: Option<String>,
    diagnostics: Vec<Diagnostic>,
    status: String,
    status_tone: StatusTone,
    modal_error: Option<String>,
    children: Vec<ManagedChild>,
    next_child_id: u64,
    relay_testing: bool,
    relay_test_remaining: usize,
    relay_test_failed: bool,
    modal: Modal,
    tx: mpsc::Sender<ManagerEvent>,
    rx: mpsc::Receiver<ManagerEvent>,
}

impl ManagerApp {
    fn new(args: Args) -> Self {
        let (config_path, config_error) =
            prepare_default_data_path(args.config, "dfy-relay-profiles.toml");
        let (devices_path, devices_error) =
            prepare_default_data_path(args.devices, "dfy-devices.toml");
        let data_path_error = config_error.or(devices_error);
        let (store, store_error) = match RelayProfileStore::load(&config_path) {
            Ok(store) => (store, data_path_error.clone()),
            Err(err) => (
                RelayProfileStore::new(&config_path),
                Some(match &data_path_error {
                    Some(error) => format!("{error}\n中继配置读取失败：{err}"),
                    None => format!("中继配置读取失败：{err}"),
                }),
            ),
        };
        let (book, book_error) = match DeviceBook::load(&devices_path) {
            Ok(book) => (book, None),
            Err(err) => (
                DeviceBook {
                    path: devices_path,
                    devices: Vec::new(),
                },
                Some(match &data_path_error {
                    Some(error) => format!("{error}\n设备列表读取失败：{err}"),
                    None => format!("设备列表读取失败：{err}"),
                }),
            ),
        };
        let (display_backend, display_error) = match create_backend() {
            Ok(backend) => (Some(Arc::from(backend)), None),
            Err(err) => (None, Some(format!("虚拟显示后端不可用：{err}"))),
        };
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            page: args
                .tab
                .as_deref()
                .and_then(Page::parse)
                .unwrap_or(Page::Devices),
            store,
            book,
            store_error,
            book_error,
            dfy_path: resolve_dfy_path(args.dfy),
            host_profile: config_path.with_file_name("dfy-host.toml"),
            background_running: false,
            startup_enabled: false,
            permissions: None,
            permissions_note: String::new(),
            permissions_attempted: false,
            host_busy: false,
            local_ip: detect_local_lan_ip(),
            local_ipv6: detect_global_ipv6(),
            brand_icon: None,
            connect: ConnectForm::default(),
            agent: AgentForm::default(),
            search: String::new(),
            display_draft: DisplayDraft::default(),
            display_backend,
            displays: Vec::new(),
            display_busy: false,
            display_error,
            diagnostics: Vec::new(),
            status: "就绪。连接一台设备，或允许这台电脑被远程控制。".into(),
            status_tone: StatusTone::Neutral,
            modal_error: None,
            children: Vec::new(),
            next_child_id: 1,
            relay_testing: false,
            relay_test_remaining: 0,
            relay_test_failed: false,
            modal: Modal::None,
            tx,
            rx,
        };
        app.refresh_diagnostics();
        app.refresh_displays();
        app.queue_host_operation(HostOperation::Refresh);
        app
    }

    fn set_status(&mut self, message: impl Into<String>, error: bool) {
        self.status = message.into();
        self.status_tone = if error {
            StatusTone::Error
        } else {
            StatusTone::Success
        };
        self.modal_error = if error {
            Some(self.status.clone())
        } else {
            None
        };
    }

    fn set_progress_status(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.status_tone = StatusTone::Progress;
        self.modal_error = None;
    }

    fn set_modal(&mut self, modal: Modal) {
        self.modal_error = None;
        self.modal = modal;
    }

    fn drain_events(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                ManagerEvent::HostDone { action, result } => {
                    self.host_busy = false;
                    match result {
                        Ok((status, saved_profile)) => {
                            if let Some((profile, password)) = saved_profile {
                                let virtual_spec = profile.virtual_spec();
                                self.agent.host = profile.host;
                                self.agent.port = profile.port.to_string();
                                self.agent.password = password;
                                self.agent.allow_input = profile.allow_input;
                                self.agent.allow_clipboard = profile.allow_clipboard;
                                self.agent.audio_out = profile.audio_out;
                                self.agent.use_relay = profile.use_relay;
                                self.agent.relay_tag = profile.relay_tag.clone();
                                self.agent.virtual_displays = profile.virtual_displays;
                                self.agent.virtual_monitor = profile.virtual_monitor;
                                self.agent.virtual_spec = virtual_spec;
                                if profile.use_relay && self.store.get(&profile.relay_id).is_some()
                                {
                                    if let Err(err) = self.store.set_active(&profile.relay_id) {
                                        self.set_status(format!("恢复中继选择失败：{err}"), true);
                                    }
                                }
                            }
                            self.background_running = status.running;
                            self.startup_enabled = status.startup_registered;
                            if action != HostActionKind::Refresh {
                                self.set_status(
                                    match action {
                                        HostActionKind::Start => {
                                            "被控端已在后台运行；关闭管理端后仍会继续"
                                        }
                                        HostActionKind::Stop => {
                                            "后台被控端已停止；登录自启动设置保持不变"
                                        }
                                        HostActionKind::Startup => {
                                            "已更新登录自启动；仅在当前用户登录后的桌面会话运行"
                                        }
                                        HostActionKind::Refresh => "后台状态已刷新",
                                    },
                                    false,
                                );
                            }
                        }
                        Err(err) => self.set_status(err, true),
                    }
                }
                ManagerEvent::RelayHealth { id, health } => {
                    self.relay_test_failed |= !health.ok;
                    if let Err(err) = self.store.update_health(&id, health.clone()) {
                        self.set_status(format!("保存中继健康状态失败：{err}"), true);
                    } else if let Err(err) = self.store.save() {
                        self.set_status(format!("保存中继配置失败：{err}"), true);
                    }
                    self.relay_test_remaining = self.relay_test_remaining.saturating_sub(1);
                    if self.relay_test_remaining == 0 {
                        self.relay_testing = false;
                        self.set_status(
                            if self.relay_test_failed {
                                "中继测试完成，部分服务器不可达"
                            } else {
                                "中继测试完成，全部可达"
                            },
                            self.relay_test_failed,
                        );
                    }
                }
                ManagerEvent::Displays(result) => {
                    let was_progress = self.status_tone == StatusTone::Progress;
                    match result {
                        Ok(displays) => {
                            self.displays = displays;
                            self.display_error = None;
                            if was_progress {
                                self.status_tone = StatusTone::Neutral;
                            }
                        }
                        Err(err) => {
                            self.display_error = Some(err.clone());
                            self.displays.clear();
                            if was_progress {
                                self.set_status("虚拟显示后端当前不可用；物理桌面仍可使用", true);
                            }
                        }
                    }
                    self.display_busy = false;
                }
                ManagerEvent::DisplayDone { action, result } => {
                    self.display_busy = false;
                    match result {
                        Ok(()) => {
                            let message = match action {
                                DisplayAction::Create => "虚拟显示已创建",
                                DisplayAction::Update => "虚拟显示参数已更新",
                                DisplayAction::Destroy => "虚拟显示已删除",
                            };
                            self.set_status(message, false);
                            self.refresh_displays();
                        }
                        Err(err) => self.set_status(err, true),
                    }
                }
                ManagerEvent::ChildOutput { id, line } => {
                    if let Some(child) = self.children.iter_mut().find(|child| child.id == id) {
                        child.last_output = line;
                    }
                }
            }
        }
    }

    fn poll_children(&mut self) {
        let mut exited = Vec::new();
        let now = Instant::now();
        for child in &mut self.children {
            match child.child.try_wait() {
                Ok(Some(status)) => {
                    child.stop.mark_exited();
                    exited.push((
                        child.id,
                        child.kind.clone(),
                        child.label.clone(),
                        child.last_output.clone(),
                        status.code(),
                        child.stop.force_sent,
                    ));
                }
                Ok(None) if child.stop.force_due(now) => {
                    if child.child.kill().is_ok() {
                        child.stop.mark_force_sent();
                    }
                }
                Err(_) if child.stop.force_due(now) => {
                    if child.child.kill().is_ok() {
                        child.stop.mark_force_sent();
                    }
                }
                Ok(None) | Err(_) => {}
            }
        }
        self.children
            .retain(|child| !exited.iter().any(|(id, ..)| *id == child.id));
        for (_, kind, label, output, code, forced) in exited {
            if let ChildKind::Viewer {
                device_id: Some(id),
            } = &kind
            {
                if let Err(err) = self.book.touch(id).and_then(|_| self.book.save()) {
                    self.set_status(format!("更新最近使用时间失败：{err}"), true);
                }
            }
            let detail = if forced {
                format!("{label} 未在限定时间内关闭，已强制停止")
            } else {
                let exit =
                    code.map_or_else(|| "信号终止".to_string(), |code| format!("退出码 {code}"));
                if output.is_empty() {
                    format!("{label} 已{exit}")
                } else {
                    format!("{label} 已{exit}：{output}")
                }
            };
            self.set_status(detail, forced || code != Some(0));
        }
    }

    fn refresh_diagnostics(&mut self) {
        let dfy_exists = self.dfy_path.exists();
        let config_ready = self
            .store
            .path()
            .parent()
            .map(|parent| parent.exists() || parent.as_os_str().is_empty())
            .unwrap_or(true);
        let selected = self.store.selected();
        let relay_ok = selected.is_some_and(|profile| profile.health.ok);
        let backend_ok = self
            .display_backend
            .as_ref()
            .is_some_and(|backend| backend.is_available());
        self.diagnostics = vec![
            Diagnostic {
                name: "dfy 可执行文件".into(),
                ok: dfy_exists,
                detail: self.dfy_path.display().to_string(),
            },
            Diagnostic {
                name: "配置目录".into(),
                ok: config_ready,
                detail: self
                    .store
                    .path()
                    .parent()
                    .unwrap_or_else(|| Path::new("."))
                    .display()
                    .to_string(),
            },
            Diagnostic {
                name: "当前中继".into(),
                ok: relay_ok,
                detail: selected.map_or_else(
                    || "尚未配置中继；直连不受影响".into(),
                    |profile| {
                        profile.health.error.clone().unwrap_or_else(|| {
                            profile.health.rtt_ms.map_or_else(
                                || "已配置，尚未测试".into(),
                                |rtt| format!("{} · {rtt:.1} ms", profile.endpoint()),
                            )
                        })
                    },
                ),
            },
            Diagnostic {
                name: "虚拟显示后端".into(),
                ok: backend_ok,
                detail: if backend_ok {
                    "驱动或后端可用".into()
                } else {
                    "未安装或当前环境不支持；物理桌面仍可使用".into()
                },
            },
            Diagnostic {
                name: "活动子进程".into(),
                ok: true,
                detail: format!("{} 个 Viewer / Agent 正在运行", self.children.len()),
            },
        ];
    }

    fn test_relay(&mut self, id: String) {
        if self.relay_testing {
            self.set_status("已有中继测试正在运行", true);
            return;
        }
        let Some(profile) = self.store.get(&id).cloned() else {
            self.set_status("找不到要测试的中继档案", true);
            return;
        };
        self.relay_testing = true;
        self.relay_test_remaining = 1;
        self.relay_test_failed = false;
        self.set_progress_status(format!("正在测试 {}…", profile.name));
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let health = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|err| err.to_string())
                .and_then(|runtime| {
                    runtime
                        .block_on(probe_relay_health(&profile, Duration::from_secs(5)))
                        .map_err(|err| format!("{err:#}"))
                })
                .unwrap_or_else(HealthStatus::failure);
            let _ = tx.send(ManagerEvent::RelayHealth {
                id: profile.id,
                health,
            });
        });
    }

    fn test_all_relays(&mut self) {
        if self.relay_testing {
            return;
        }
        let profiles = self.store.profiles().to_vec();
        if profiles.is_empty() {
            self.set_status("先添加一台中继服务器", true);
            return;
        }
        self.relay_testing = true;
        self.relay_test_remaining = profiles.len();
        self.relay_test_failed = false;
        self.set_progress_status(format!("正在测试 {} 台中继…", profiles.len()));
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            for profile in profiles {
                let health = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|err| err.to_string())
                    .and_then(|runtime| {
                        runtime
                            .block_on(probe_relay_health(&profile, Duration::from_secs(5)))
                            .map_err(|err| format!("{err:#}"))
                    })
                    .unwrap_or_else(HealthStatus::failure);
                let _ = tx.send(ManagerEvent::RelayHealth {
                    id: profile.id,
                    health,
                });
            }
        });
    }

    fn refresh_displays(&mut self) {
        if self.display_busy {
            return;
        }
        let Some(backend) = self.display_backend.clone() else {
            self.display_error = Some("当前平台没有可用的虚拟显示后端".into());
            return;
        };
        self.display_busy = true;
        self.set_progress_status("正在读取虚拟显示…");
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = backend.list().map_err(|err| err.to_string());
            let _ = tx.send(ManagerEvent::Displays(result));
        });
    }

    fn create_display(&mut self) {
        let spec = match self.display_draft.spec() {
            Ok(spec) => spec,
            Err(err) => {
                self.set_status(format!("显示参数无效：{err}"), true);
                return;
            }
        };
        self.run_display_operation(DisplayAction::Create, spec, None);
    }

    fn update_display(&mut self, display: &VirtualDisplayInfo, dynamic_modes: bool) {
        let spec = match self
            .display_draft
            .spec_for_update(&display.spec, dynamic_modes)
        {
            Ok(spec) => spec,
            Err(err) => {
                self.set_status(format!("显示参数无效：{err}"), true);
                return;
            }
        };
        self.run_display_operation(DisplayAction::Update, spec, Some(display.id));
    }

    fn destroy_display(&mut self, id: u32) {
        self.run_display_operation(
            DisplayAction::Destroy,
            VirtualDisplaySpec::default(),
            Some(id),
        );
    }

    fn run_display_operation(
        &mut self,
        action: DisplayAction,
        spec: VirtualDisplaySpec,
        id: Option<u32>,
    ) {
        if self.display_busy {
            self.set_status("另一项显示操作正在执行", true);
            return;
        }
        let Some(backend) = self.display_backend.clone() else {
            self.set_status("虚拟显示后端不可用", true);
            return;
        };
        self.display_busy = true;
        self.set_progress_status("正在操作虚拟显示…");
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = match (action, id) {
                (DisplayAction::Create, None) => backend.create(&spec).map(|_| ()),
                (DisplayAction::Update, Some(id)) => backend.update(id, &spec),
                (DisplayAction::Destroy, Some(id)) => backend.destroy(id),
                _ => Err(anyhow::anyhow!("虚拟显示操作参数不完整")),
            }
            .map_err(|err| err.to_string());
            let _ = tx.send(ManagerEvent::DisplayDone { action, result });
        });
    }

    fn save_relay_form(&mut self, form: &RelayForm) -> Result<()> {
        let name = form.name.trim().to_string();
        let host = form.host.trim().to_string();
        if name.is_empty() || host.is_empty() {
            bail!("请填写中继名称和主机地址");
        }
        let port = form.port.trim().parse().context("端口必须是整数")?;
        let priority = form.priority.trim().parse().context("优先级必须是整数")?;
        let key = if form.key.get().is_empty() {
            form.id
                .as_ref()
                .and_then(|id| self.store.get(id))
                .map(|profile| profile.key_config().to_string())
                .context("新增中继必须填写密钥")?
        } else {
            form.key.get().to_string()
        };
        let profile_id = if let Some(id) = &form.id {
            id.clone()
        } else if form.profile_id.trim().is_empty() {
            format!("relay-{}-{}", now_ms(), random_suffix(4))
        } else {
            form.profile_id.trim().to_string()
        };
        let region = form.region.trim().to_string();
        let mut profile = RelayProfile::new(
            profile_id,
            name,
            host,
            port,
            key,
            (!region.is_empty()).then_some(region),
            priority,
            form.preferred,
            form.tls,
        )?;
        if let Some(id) = &form.id {
            if let Some(previous) = self.store.get(id) {
                profile.health = previous.health.clone();
            }
            if self.store.get_mut(id).is_none() {
                bail!("要编辑的中继档案不存在");
            }
            let current = self.store.get_mut(id).expect("checked above");
            *current = profile;
        } else {
            self.store.add(profile)?;
        }
        self.store.save()?;
        self.set_status("中继档案已保存", false);
        Ok(())
    }

    fn save_device_form(&mut self, form: &DeviceForm) -> Result<()> {
        let name = form.name.trim().to_string();
        let addr = normalize_addr(&form.addr)?;
        if name.is_empty() {
            bail!("请填写设备名称");
        }
        let mut entry = if let Some(id) = &form.id {
            let mut entry = self.book.get(id).cloned().context("要编辑的设备不存在")?;
            entry.name = name;
            entry.addr = addr;
            entry.favorite = form.favorite;
            entry.use_relay = form.use_relay;
            entry.relay_tag = form.relay_tag.trim().into();
            entry.fingerprint = form.fingerprint.trim().into();
            entry
        } else {
            let mut entry = DeviceEntry::new(name, addr);
            entry.favorite = form.favorite;
            entry.use_relay = form.use_relay;
            entry.relay_tag = form.relay_tag.trim().into();
            entry.fingerprint = form.fingerprint.trim().into();
            entry
        };
        let previous_credential = self
            .book
            .get(&entry.id)
            .and_then(|item| item.credential.clone());
        if !form.remember_password {
            entry.credential = None;
        } else if !form.password.get().is_empty() {
            validate_password(form.password.get())?;
            entry.credential = Some(protect_device_password(&entry.id, form.password.get())?);
        } else {
            entry.credential = previous_credential;
        }
        if entry.use_relay {
            validate_relay_tag(&entry.relay_tag)?;
        }
        if !entry.fingerprint.is_empty() {
            validate_fingerprint(&entry.fingerprint)?;
        }
        self.book.upsert(entry);
        self.book.save()?;
        self.set_status("设备已保存；口令仅保存在系统安全存储中", false);
        Ok(())
    }

    fn connect_form(&mut self) {
        // A control request applies to this submission only, including validation or launch failure.
        let request_control = self.connect.take_control_request();
        let clipboard = self.connect.take_clipboard_request();
        let addr = match normalize_addr(&self.connect.addr) {
            Ok(addr) => addr,
            Err(err) => {
                self.set_status(err.to_string(), true);
                return;
            }
        };
        let password = Zeroizing::new(self.connect.password.get().to_string());
        let request = ViewerRequest {
            label: if self.connect.name.trim().is_empty() {
                addr.clone()
            } else {
                self.connect.name.trim().to_string()
            },
            addr: addr.clone(),
            use_relay: self.connect.use_relay,
            relay_tag: self.connect.relay_tag.trim().to_string(),
            fingerprint: self.connect.fingerprint.trim().to_string(),
            clipboard,
            request_control,
            device_id: None,
        };
        match self.launch_viewer(request.clone(), &password) {
            Ok(()) => {
                if self.connect.remember_password {
                    let name = if self.connect.name.trim().is_empty() {
                        addr.clone()
                    } else {
                        self.connect.name.trim().to_string()
                    };
                    let relay_tag = self.connect.relay_tag.trim().to_string();
                    let mut entry = self
                        .book
                        .matching_connection(&addr, self.connect.use_relay, &relay_tag)
                        .cloned()
                        .unwrap_or_else(|| DeviceEntry::new(name.clone(), addr.clone()));
                    if !self.connect.name.trim().is_empty() {
                        entry.name = name;
                    }
                    entry.use_relay = self.connect.use_relay;
                    entry.relay_tag = relay_tag;
                    entry.fingerprint = self.connect.fingerprint.trim().into();
                    entry.last_used_ms = now_ms();
                    let credential = protect_device_password(&entry.id, password.as_str());
                    if let Err(err) = &credential {
                        entry.credential = None;
                        self.set_status(format!("已连接；设备已保存，但口令加密失败：{err}"), true);
                        self.connect.remember_password = false;
                    } else {
                        entry.credential = credential.ok();
                    }
                    self.book.upsert(entry);
                    if let Err(err) = self.book.save() {
                        self.set_status(format!("已连接，但保存设备失败：{err}"), true);
                    } else if self.connect.remember_password {
                        self.set_status("已连接，并保存为可直接重连的设备", false);
                    }
                } else {
                    self.set_status(format!("已打开 {} 的远控窗口", request.label), false);
                }
                self.connect.password.clear();
            }
            Err(err) => self.set_status(err.to_string(), true),
        }
    }

    fn connect_device(&mut self, id: String) {
        let Some(entry) = self.book.get(&id).cloned() else {
            self.set_status("设备已不存在，请刷新列表", true);
            return;
        };
        if entry.credential.is_some() {
            match load_device_password(&entry) {
                Ok(password) => {
                    if let Err(err) =
                        self.connect_saved_with_password(&id, &password, true, false, false)
                    {
                        self.set_status(err.to_string(), true);
                    }
                }
                Err(err) => {
                    self.set_modal(Modal::ConnectDevice(ConnectDeviceModal {
                        device_id: id,
                        name: entry.name,
                        addr: entry.addr,
                        password: Secret::default(),
                        request_control: false,
                        clipboard: false,
                        show_password: false,
                        remember_password: true,
                        focus_requested: false,
                    }));
                    self.set_status(err.to_string(), true);
                }
            }
            return;
        }
        self.set_modal(Modal::ConnectDevice(ConnectDeviceModal {
            device_id: id,
            name: entry.name,
            addr: entry.addr,
            password: Secret::default(),
            request_control: false,
            clipboard: false,
            show_password: false,
            remember_password: true,
            focus_requested: false,
        }));
    }

    fn connect_saved_with_password(
        &mut self,
        device_id: &str,
        password: &str,
        remember_password: bool,
        request_control: bool,
        clipboard: bool,
    ) -> Result<()> {
        let mut entry = self
            .book
            .get(device_id)
            .cloned()
            .context("设备已不存在，请刷新列表")?;
        self.launch_viewer(
            Self::saved_device_viewer_request(&entry, request_control, clipboard),
            password,
        )?;
        if remember_password && entry.credential.is_none() {
            entry.credential = Some(protect_device_password(&entry.id, password)?);
            self.book.upsert(entry);
            self.book.save()?;
        }
        Ok(())
    }

    fn saved_device_viewer_request(
        entry: &DeviceEntry,
        request_control: bool,
        clipboard: bool,
    ) -> ViewerRequest {
        ViewerRequest {
            label: entry.name.clone(),
            addr: entry.addr.clone(),
            use_relay: entry.use_relay,
            relay_tag: entry.relay_tag.clone(),
            fingerprint: entry.fingerprint.clone(),
            clipboard,
            request_control,
            device_id: Some(entry.id.clone()),
        }
    }

    fn launch_viewer(&mut self, request: ViewerRequest, password: &str) -> Result<()> {
        validate_password(password)?;
        validate_addr(&request.addr)?;
        if request.use_relay {
            validate_relay_tag(&request.relay_tag)?;
            if self.store.selected().is_none() {
                bail!("请先添加并选择一台中继服务器");
            }
        }
        if !request.fingerprint.is_empty() {
            validate_fingerprint(&request.fingerprint)?;
        }
        let relay_id = self.store.selected().map(|profile| profile.id.clone());
        let command = view_command(
            &self.dfy_path,
            &request,
            self.store.path(),
            relay_id.as_deref(),
        )?;
        self.spawn_dfy(
            command,
            password,
            ChildKind::Viewer {
                device_id: request.device_id,
            },
            "远控窗口",
        )?;
        self.set_status(format!("已打开 {} 的远控窗口", request.label), false);
        Ok(())
    }

    fn agent_request(&self) -> Result<AgentRequest> {
        validate_password(self.agent.password.get())?;
        let host = self.agent.host.trim().to_string();
        let port = self.agent.port.trim().parse().context("端口必须是整数")?;
        let bind = format!("{host}:{port}")
            .parse::<std::net::SocketAddr>()
            .context("监听地址必须是 IP:端口，例如 0.0.0.0:21116")?;
        if bind.port() == 0 {
            bail!("监听端口不能为 0");
        }
        if self.agent.virtual_displays > 0
            && self.agent.virtual_monitor >= self.agent.virtual_displays
        {
            bail!("采集虚拟显示索引超出范围");
        }
        self.agent.virtual_spec.validate()?;
        if self.agent.use_relay {
            validate_relay_tag(&self.agent.relay_tag)?;
            if self.store.selected().is_none() {
                bail!("请先添加并选择一台中继服务器");
            }
        }
        Ok(AgentRequest {
            host,
            port,
            allow_input: self.agent.allow_input,
            allow_clipboard: self.agent.allow_clipboard,
            audio_out: self.agent.audio_out,
            use_relay: self.agent.use_relay,
            relay_tag: self.agent.relay_tag.trim().to_string(),
            virtual_displays: self.agent.virtual_displays,
            virtual_monitor: self.agent.virtual_monitor,
            virtual_spec: self.agent.virtual_spec.clone(),
        })
    }

    fn start_agent(&mut self) -> Result<()> {
        if self.agent_running() || self.background_running || self.host_busy {
            bail!("被控端已经在本机运行，或后台操作正在进行");
        }
        let request = self.agent_request()?;
        let relay_id = self.store.selected().map(|profile| profile.id.clone());
        let command = agent_command(
            &self.dfy_path,
            &request,
            self.store.path(),
            relay_id.as_deref(),
        )?;
        let password = Zeroizing::new(self.agent.password.get().to_string());
        self.spawn_dfy(command, &password, ChildKind::Agent, "被控端")?;
        self.set_status(
            format!("被控端已启动：{}:{}", request.host, request.port),
            false,
        );
        Ok(())
    }

    fn host_start_options(&self) -> Result<HostStartOptions> {
        Ok(HostStartOptions {
            request: self.agent_request()?,
            password: self.agent.password.clone(),
            relay_config: self.store.path().to_path_buf(),
            relay_id: self.store.selected().map(|profile| profile.id.clone()),
        })
    }

    fn queue_host_operation(&mut self, operation: HostOperation) {
        if self.host_busy {
            self.set_status("后台操作正在进行，请稍候", true);
            return;
        }
        let action = match &operation {
            HostOperation::Refresh => HostActionKind::Refresh,
            HostOperation::Start(_) => HostActionKind::Start,
            HostOperation::Stop => HostActionKind::Stop,
            HostOperation::Startup { .. } => HostActionKind::Startup,
        };
        let dfy = self.dfy_path.clone();
        let profile = self.host_profile.clone();
        let tx = self.tx.clone();
        self.host_busy = true;
        self.set_progress_status("正在处理后台被控端，请稍候");
        std::thread::spawn(move || {
            let result =
                run_host_operation(&dfy, &profile, operation).map_err(|err| format!("{err:#}"));
            let _ = tx.send(ManagerEvent::HostDone { action, result });
        });
    }

    fn spawn_dfy(
        &mut self,
        #[cfg_attr(not(windows), allow(unused_mut))] mut command: DfyCommand,
        password: &str,
        kind: ChildKind,
        label: &str,
    ) -> Result<()> {
        validate_password(password)?;
        #[cfg(windows)]
        let (mut child, mut child_stdin, child_stderr, close_request) = {
            let with_close_channel = matches!(&kind, ChildKind::Viewer { .. });
            if with_close_channel {
                add_manager_viewer_lifetime_args(&mut command);
            }
            let spawned = windows_spawn::spawn(&command, with_close_channel)
                .with_context(|| format!("启动 {} 失败", command.program.display()))?;
            (
                spawned.child,
                Box::new(spawned.stdin) as Box<dyn Write + Send>,
                Box::new(spawned.stderr) as Box<dyn io::Read + Send>,
                spawned.close_request,
            )
        };
        #[cfg(not(windows))]
        let (mut child, mut child_stdin, child_stderr, close_request) = {
            let mut process = Command::new(&command.program);
            process
                .args(&command.args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped());
            configure_command(&mut process);
            let mut child = spawn_command(&mut process)
                .with_context(|| format!("启动 {} 失败", command.program.display()))?;
            let stdin = child.stdin.take().context("无法打开口令输入管道")?;
            let stderr = child.stderr.take().context("无法打开错误输出管道")?;
            (
                child,
                Box::new(stdin) as Box<dyn Write + Send>,
                Box::new(stderr) as Box<dyn io::Read + Send>,
                None,
            )
        };
        let id = self.next_child_id;
        self.next_child_id = self.next_child_id.saturating_add(1);
        let input = Zeroizing::new(format!("{password}\n"));
        let write_result = child_stdin.write_all(input.as_bytes());
        drop(child_stdin);
        if let Err(err) = write_result {
            let _ = child.kill();
            let _ = child.wait();
            bail!("写入会话口令失败：{err}");
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let reader = io::BufReader::new(child_stderr);
            for line in reader.lines().map_while(Result::ok) {
                if tx.send(ManagerEvent::ChildOutput { id, line }).is_err() {
                    break;
                }
            }
        });
        self.children.push(ManagedChild {
            id,
            child,
            kind,
            label: label.to_string(),
            last_output: String::new(),
            close_request,
            stop: ChildStopLifecycle::default(),
        });
        Ok(())
    }

    fn agent_running(&self) -> bool {
        self.children
            .iter()
            .any(|child| matches!(child.kind, ChildKind::Agent))
    }

    fn viewer_count(&self) -> usize {
        self.children
            .iter()
            .filter(|child| matches!(child.kind, ChildKind::Viewer { .. }))
            .count()
    }

    fn stop_child(&mut self, id: u64) {
        let mut force_immediately = false;
        let mut closing_label = None;
        if let Some(child) = self.children.iter_mut().find(|child| child.id == id) {
            if matches!(&child.kind, ChildKind::Viewer { .. }) {
                if child.stop.requested_at.is_some() || child.stop.exited {
                    return;
                }
                if matches!(child.child.try_wait(), Ok(Some(_))) {
                    child.stop.mark_exited();
                    return;
                }
                if child.close_request.is_some() {
                    if !child.stop.request(Instant::now()) {
                        return;
                    }
                    if let Some(mut request) = child.close_request.take() {
                        let _ = write_viewer_close_request(&mut request);
                    }
                    closing_label = Some(child.label.clone());
                } else {
                    // Non-Windows Manager builds do not have the inherited close pipe;
                    // preserve their previous immediate-stop behavior.
                    force_immediately = true;
                }
            } else {
                force_immediately = true;
            }
        }
        if force_immediately {
            self.force_stop_child(id);
        } else if let Some(label) = closing_label {
            self.set_status(format!("{label} 正在关闭…"), false);
        }
    }

    fn force_stop_child(&mut self, id: u64) {
        if let Some(index) = self.children.iter().position(|child| child.id == id) {
            let mut child = self.children.remove(index);
            let label = child.label.clone();
            let _ = child.child.kill();
            let _ = child.child.wait();
            self.set_status(format!("{label} 已停止"), false);
        }
    }

    fn stop_agent(&mut self) {
        if let Some(id) = self
            .children
            .iter()
            .find(|child| matches!(child.kind, ChildKind::Agent))
            .map(|child| child.id)
        {
            self.stop_child(id);
        }
    }

    fn stop_all(&mut self) {
        let ids: Vec<u64> = self.children.iter().map(|child| child.id).collect();
        for id in ids {
            self.stop_child(id);
        }
        let deadline = Instant::now() + VIEWER_CLOSE_GRACE;
        loop {
            let mut all_exited = true;
            for child in &mut self.children {
                if matches!(child.child.try_wait(), Ok(None) | Err(_)) {
                    all_exited = false;
                    if Instant::now() >= deadline && child.child.kill().is_ok() {
                        child.stop.mark_force_sent();
                    }
                }
            }
            if all_exited || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        for child in &mut self.children {
            if matches!(child.child.try_wait(), Ok(None) | Err(_)) {
                let _ = child.child.kill();
            }
            let _ = child.child.wait();
        }
        self.children.clear();
        self.agent.password.clear();
        self.connect.password.clear();
    }

    fn request_confirmation(&mut self, title: &str, message: &str, action: ConfirmAction) {
        self.set_modal(Modal::Confirm(ConfirmState {
            title: title.into(),
            message: message.into(),
            action,
        }));
    }

    fn confirm_action(&mut self, action: ConfirmAction) -> Result<()> {
        match action {
            ConfirmAction::DeleteDevice(id) => {
                self.book.remove(&id)?;
                self.book.save()?;
                self.set_status("设备已删除", false);
            }
            ConfirmAction::DeleteRelay(id) => {
                self.store.remove(&id)?;
                self.store.save()?;
                self.set_status("中继档案已删除", false);
            }
            ConfirmAction::DestroyDisplay(id) => self.destroy_display(id),
        }
        Ok(())
    }
}

impl Drop for ManagerApp {
    fn drop(&mut self) {
        self.stop_all();
    }
}

#[derive(Clone)]
struct AgentRequest {
    host: String,
    port: u16,
    allow_input: bool,
    allow_clipboard: bool,
    audio_out: bool,
    use_relay: bool,
    relay_tag: String,
    virtual_displays: u32,
    virtual_monitor: u32,
    virtual_spec: VirtualDisplaySpec,
}

fn quick_connect_route_ready(use_relay: bool, has_selected_relay: bool) -> bool {
    !use_relay || has_selected_relay
}

fn quick_connect_should_submit(route_ready: bool, clicked: bool, enter: bool) -> bool {
    route_ready && (clicked || enter)
}

fn view_command(
    dfy: &Path,
    request: &ViewerRequest,
    relay_config: &Path,
    relay_id: Option<&str>,
) -> Result<DfyCommand> {
    let addr = normalize_addr(&request.addr)?;
    if !request.fingerprint.is_empty() {
        validate_fingerprint(&request.fingerprint)?;
    }
    if request.use_relay {
        validate_relay_tag(&request.relay_tag)?;
        if relay_id.is_none() {
            bail!("没有可用的中继档案");
        }
    }
    let mut command = DfyCommand::new(dfy);
    command.args(["view", "--ui", "--password-stdin"]);
    if request.request_control {
        command.arg("--control");
    }
    command.arg("--addr").arg(addr);
    if request.clipboard {
        command.arg("--clipboard");
    }
    if !request.fingerprint.is_empty() {
        command
            .arg("--expect-fingerprint")
            .arg(&request.fingerprint);
    }
    if request.use_relay {
        // 直连优先、失败/劣化时用中继；用户不需要自己判断线路。
        command.arg("--auto-path");
        command
            .arg("--relay-profile")
            .arg(relay_id.expect("checked above"));
        command.arg("--relay-profiles-config").arg(relay_config);
        command.arg("--relay-tag").arg(&request.relay_tag);
    }
    Ok(command)
}

fn agent_command(
    dfy: &Path,
    request: &AgentRequest,
    relay_config: &Path,
    relay_id: Option<&str>,
) -> Result<DfyCommand> {
    if request.use_relay {
        validate_relay_tag(&request.relay_tag)?;
        if relay_id.is_none() {
            bail!("没有可用的中继档案");
        }
    }
    let mut command = DfyCommand::new(dfy);
    command.args(["agent", "--password-stdin"]);
    command.arg("--host").arg(&request.host);
    command.arg("--port").arg(request.port.to_string());
    if request.allow_input {
        command.arg("--allow-input");
    }
    if request.allow_clipboard {
        command.arg("--allow-clipboard");
    }
    if request.audio_out {
        command.arg("--audio-out");
    }
    if request.virtual_displays > 0 {
        command
            .arg("--virtual-displays")
            .arg(request.virtual_displays.to_string());
        command
            .arg("--virtual-monitor")
            .arg(request.virtual_monitor.to_string());
    }
    if request.use_relay {
        // 直连优先、失败/劣化时用中继；用户不需要自己判断线路。
        command.arg("--auto-path");
        command
            .arg("--relay-profile")
            .arg(relay_id.expect("checked above"));
        command.arg("--relay-profiles-config").arg(relay_config);
        command.arg("--relay-tag").arg(&request.relay_tag);
    }
    Ok(command)
}

fn push_opt(command: &mut Command, name: &str, value: &str) {
    command.arg(format!("--{name}={value}"));
}

fn host_save_command(
    dfy: &Path,
    config: &Path,
    request: &AgentRequest,
    relay_config: &Path,
    relay_id: Option<&str>,
) -> Result<Command> {
    if request.use_relay {
        validate_relay_tag(&request.relay_tag)?;
        if relay_id.is_none() {
            bail!("没有可用的中继档案");
        }
    }
    let spec = &request.virtual_spec;
    let mut command = Command::new(dfy);
    command
        .arg("host")
        .arg("--config")
        .arg(config)
        .args(["save", "--password-stdin"]);
    push_opt(&mut command, "host", &request.host);
    push_opt(&mut command, "port", &request.port.to_string());
    push_opt(&mut command, "monitor", "0");
    push_opt(
        &mut command,
        "virtual-displays",
        &request.virtual_displays.to_string(),
    );
    push_opt(
        &mut command,
        "virtual-monitor",
        &request.virtual_monitor.to_string(),
    );
    push_opt(&mut command, "virtual-width", &spec.width.to_string());
    push_opt(&mut command, "virtual-height", &spec.height.to_string());
    push_opt(
        &mut command,
        "virtual-refresh-hz",
        &spec.refresh_hz.to_string(),
    );
    push_opt(&mut command, "virtual-dpi", &spec.dpi.to_string());
    push_opt(&mut command, "virtual-name", &spec.name_hint);
    push_opt(&mut command, "fps", "60");
    push_opt(&mut command, "bitrate-kbps", "8000");
    if request.allow_input {
        command.arg("--allow-input");
    }
    if request.allow_clipboard {
        command.arg("--allow-clipboard");
    }
    if request.audio_out {
        command.arg("--audio-out");
    }
    if request.use_relay {
        push_opt(
            &mut command,
            "relay-profile",
            relay_id.expect("checked above"),
        );
        push_opt(
            &mut command,
            "relay-config",
            relay_config.to_str().context("中继配置路径不是 UTF-8")?,
        );
        push_opt(&mut command, "relay-tag", &request.relay_tag);
    }
    Ok(command)
}

fn load_saved_host_profile(config: &Path) -> Result<Option<(dfy_lifecycle::HostProfile, Secret)>> {
    let profile = match dfy_lifecycle::load_profile(config) {
        Ok(profile) => profile,
        Err(error) => match error.downcast_ref::<std::io::Error>() {
            Some(io) if io.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            _ => return Err(error),
        },
    };
    let config = config.canonicalize().context("解析后台配置路径失败")?;
    let account = hex::encode(blake3::hash(config.to_string_lossy().as_bytes()).as_bytes());
    let bytes = Zeroizing::new(dfy_secrets::unprotect(
        "remote.dafeiyu.host",
        &account,
        &profile.credential,
    )?);
    let password = String::from_utf8(bytes.to_vec()).context("后台会话口令格式无效")?;
    validate_password(&password)?;
    Ok(Some((profile, Secret::new(password))))
}

fn save_host_profile(dfy: &Path, config: &Path, options: &HostStartOptions) -> Result<()> {
    validate_password(options.password.get())?;
    let mut command = host_save_command(
        dfy,
        config,
        &options.request,
        &options.relay_config,
        options.relay_id.as_deref(),
    )?;
    configure_command(&mut command);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = spawn_command(&mut command).context("保存后台 Host 配置失败")?;
    let input = Zeroizing::new(format!("{}\n", options.password.get()));
    if let Err(err) = child
        .stdin
        .take()
        .context("无法打开口令输入管道")?
        .write_all(input.as_bytes())
    {
        let _ = child.kill();
        let _ = child.wait();
        bail!("写入会话口令失败：{err}");
    }
    let output = child.wait_with_output()?;
    if !output.status.success() {
        bail!(
            "保存后台 Host 配置失败：{}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

fn run_host_action(dfy: &Path, config: &Path, action: &[&str]) -> Result<()> {
    let mut command = Command::new(dfy);
    command.args(["host", "--config"]).arg(config).args(action);
    configure_command(&mut command);
    let output = command_output(&mut command).context("执行后台 Host 命令失败")?;
    if !output.status.success() {
        let detail = if output.stderr.is_empty() {
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        } else {
            String::from_utf8_lossy(&output.stderr).trim().to_string()
        };
        bail!("dfy host {} 失败：{detail}", action.join(" "));
    }
    Ok(())
}

fn host_status(dfy: &Path, config: &Path) -> Result<HostStatusSnapshot> {
    let mut command = Command::new(dfy);
    command
        .args(["host", "--config"])
        .arg(config)
        .args(["status", "--json"]);
    configure_command(&mut command);
    let output = command_output(&mut command).context("读取后台 Host 状态失败")?;
    if !output.status.success() {
        bail!("读取后台 Host 状态失败");
    }
    let status: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    Ok(HostStatusSnapshot {
        running: status["running"].as_bool().unwrap_or(false),
        startup_registered: status["startup_registered"].as_bool().unwrap_or(false),
    })
}

fn run_host_operation(
    dfy: &Path,
    config: &Path,
    operation: HostOperation,
) -> Result<HostOperationResult> {
    match operation {
        HostOperation::Refresh => {
            let profile = load_saved_host_profile(config)?;
            Ok((host_status(dfy, config)?, profile))
        }
        HostOperation::Start(options) => {
            save_host_profile(dfy, config, &options)?;
            run_host_action(dfy, config, &["start"])?;
            Ok((host_status(dfy, config)?, None))
        }
        HostOperation::Stop => {
            run_host_action(dfy, config, &["stop"])?;
            Ok((host_status(dfy, config)?, None))
        }
        HostOperation::Startup { enabled, options } => {
            if enabled {
                let options = options.context("启用登录自启动缺少被控端配置")?;
                save_host_profile(dfy, config, &options)?;
                run_host_action(dfy, config, &["stop"])?;
                run_host_action(dfy, config, &["startup", "enable"])?;
            } else {
                run_host_action(dfy, config, &["startup", "disable"])?;
            }
            Ok((host_status(dfy, config)?, None))
        }
    }
}

fn configure_command(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

fn spawn_command(command: &mut Command) -> io::Result<std::process::Child> {
    #[cfg(windows)]
    let _spawn_guard = windows_spawn::process_spawn_lock()?;
    command.spawn()
}

fn command_output(command: &mut Command) -> io::Result<std::process::Output> {
    // `wait_with_output` only returns captured bytes when the child's stdio is
    // piped; without this the Host status query silently parsed empty output and
    // the UI showed "EOF while parsing a value at line 1 column 0".
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    spawn_command(command)?.wait_with_output()
}

fn validate_password(password: &str) -> Result<()> {
    dfy_transport::validate_session_password(password)?;
    Ok(())
}

fn normalize_addr(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("请输入设备地址，例如 192.168.1.20 或 192.168.1.20:{DEFAULT_PORT}");
    }
    if let Ok(addr) = trimmed.parse::<SocketAddr>() {
        if addr.port() == 0 {
            bail!("端口号不能为 0");
        }
        return Ok(addr.to_string());
    }
    let bare = trimmed
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(trimmed);
    if let Ok(ip) = bare.parse::<std::net::IpAddr>() {
        return Ok(SocketAddr::new(ip, DEFAULT_PORT).to_string());
    }
    bail!("地址格式无效，请输入 IP 或 IP:端口（例如 192.168.1.20 或 192.168.1.20:{DEFAULT_PORT}）")
}

fn validate_addr(addr: &str) -> Result<()> {
    normalize_addr(addr).map(|_| ())
}

fn parse_connect_snippet(raw: &str) -> Option<(String, String)> {
    let mut parts = raw.split_whitespace();
    let first = parts.next()?;
    let second = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let addr = normalize_addr(first).ok()?;
    Some((addr, second.to_string()))
}

fn detect_local_lan_ip() -> String {
    if let Ok(socket) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = socket.local_addr() {
                let ip = addr.ip();
                if !ip.is_unspecified() {
                    return ip.to_string();
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

fn detect_global_ipv6() -> Option<String> {
    let socket = std::net::UdpSocket::bind("[::]:0").ok()?;
    socket.connect("[2001:4860:4860::8888]:80").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    let std::net::IpAddr::V6(ip) = ip else {
        return None;
    };
    // Ipv6Addr::is_unique_local / is_unicast_link_local need Rust 1.84; keep MSRV 1.75.
    let octets = ip.octets();
    let unique_local = octets[0] & 0xfe == 0xfc;
    let link_local = octets[0] == 0xfe && octets[1] & 0xc0 == 0x80;
    if ip.is_unspecified() || ip.is_loopback() || link_local || unique_local {
        return None;
    }
    Some(ip.to_string())
}

fn display_agent_addr(host: &str, port: &str, lan_ip: &str, global_ipv6: Option<&str>) -> String {
    let trimmed = host.trim();
    if trimmed.is_empty() || trimmed == "0.0.0.0" || trimmed == "::" {
        match global_ipv6 {
            Some(ipv6) => format!("[{ipv6}]:{port}"),
            None => format!("{lan_ip}:{port}"),
        }
    } else if trimmed.contains(':') && !trimmed.starts_with('[') {
        format!("[{trimmed}]:{port}")
    } else {
        format!("{trimmed}:{port}")
    }
}

fn validate_relay_tag(tag: &str) -> Result<()> {
    if tag.len() != 32 || !tag.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("中继会合 tag 必须是 32 位十六进制字符");
    }
    Ok(())
}

fn validate_fingerprint(fingerprint: &str) -> Result<()> {
    if fingerprint.len() != 64 || !fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("证书指纹必须是 64 位十六进制字符");
    }
    Ok(())
}

async fn resolve_relay_addr(profile: &RelayProfile) -> Result<SocketAddr> {
    if let Ok(addr) = profile.addr() {
        return Ok(addr);
    }
    let lookup = format!("{}:{}", profile.host, profile.port);
    tokio::net::lookup_host(lookup)
        .await?
        .next()
        .with_context(|| format!("中继主机 {} 没有可用地址", profile.host))
}

async fn probe_relay_health(profile: &RelayProfile, timeout: Duration) -> Result<HealthStatus> {
    const PROBE_BYTES: usize = 1200;
    const PROBE_PACKETS: u8 = 8;
    const PROBE_MAGIC: [u8; 4] = [0xDF, 0x59, 0x50, 0x52];

    let addr = resolve_relay_addr(profile).await?;
    let key = profile.key()?;
    let mut tag = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut tag);
    let options = RelaySocketOptions {
        bind_timeout: timeout.max(Duration::from_millis(1)),
        retry_interval: Duration::from_millis(200),
        keepalive_interval: Duration::from_secs(3600),
    };
    let config = RelayClientConfig {
        relay_addr: addr,
        tag,
        role: Role::Client,
        key: *key.as_bytes(),
        nonce: dfy_transport::now_us(),
    };
    let started = Instant::now();
    let client = bind_relay_socket_with(&config, &options)
        .await
        .context("配对中继失败")?;
    let rtt = started.elapsed().as_secs_f64() * 1000.0;
    let agent = bind_relay_socket_with(
        &RelayClientConfig {
            role: Role::Agent,
            nonce: dfy_transport::now_us().wrapping_add(1),
            ..config
        },
        &options,
    )
    .await
    .context("配对中继对端失败")?;
    let relay_addr = client.peer_addr();
    let (lost, bps) = tokio::task::spawn_blocking(move || -> Result<(u64, u64)> {
        let mut payload = vec![0u8; PROBE_BYTES];
        payload[..4].copy_from_slice(&PROBE_MAGIC);
        let send_started = Instant::now();
        for index in 0..PROBE_PACKETS {
            payload[4] = index;
            client
                .socket()
                .send_to(&payload, relay_addr)
                .context("发送中继探测包失败")?;
            std::thread::sleep(Duration::from_millis(2));
        }
        let elapsed = send_started.elapsed().max(Duration::from_millis(1));
        let mut received = 0u64;
        let mut buffer = [0u8; PROBE_BYTES + 64];
        let deadline = Instant::now() + timeout.max(Duration::from_millis(500));
        while Instant::now() < deadline && received < u64::from(PROBE_PACKETS) {
            match agent.socket().recv(&mut buffer) {
                Ok(size) if size >= 4 && buffer[..4] == PROBE_MAGIC => received += 1,
                Ok(_) => {}
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(err) => return Err(err.into()),
            }
        }
        let bytes = received * PROBE_BYTES as u64;
        let bps = bytes
            .saturating_mul(8)
            .checked_div(elapsed.as_millis().max(1) as u64)
            .unwrap_or(0)
            .saturating_mul(1000);
        Ok((u64::from(PROBE_PACKETS) - received, bps))
    })
    .await
    .context("中继探测任务失败")??;
    let mut health = HealthStatus::success(rtt);
    health.loss_ppm = Some(
        lost.saturating_mul(1_000_000)
            .checked_div(u64::from(PROBE_PACKETS))
            .unwrap_or(1_000_000) as u32,
    );
    health.bandwidth_bps = Some(bps);
    Ok(health)
}

fn random_suffix(length: usize) -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(length)
        .map(char::from)
        .collect()
}

fn generate_password() -> String {
    const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let mut rng = rand::thread_rng();
    (0..16)
        .map(|_| char::from(ALPHABET[rng.gen_range(0..ALPHABET.len())]))
        .collect()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
}

fn resolve_dfy_path(explicit: Option<PathBuf>) -> PathBuf {
    if let Some(path) = explicit {
        return path;
    }
    #[cfg(windows)]
    let name = "dfy.exe";
    #[cfg(not(windows))]
    let name = "dfy";
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let sibling = parent.join(name);
            if sibling.exists() {
                return sibling;
            }
        }
    }
    PathBuf::from(name)
}

fn resolve_default_data_path(
    explicit: Option<PathBuf>,
    filename: &str,
    data_root: Option<&Path>,
) -> PathBuf {
    explicit.unwrap_or_else(|| {
        data_root
            .map(|root| root.join("Dafeiyu Remote").join(filename))
            .unwrap_or_else(|| PathBuf::from(filename))
    })
}

fn manager_data_root(home: Option<PathBuf>) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("LOCALAPPDATA")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| home.map(|dir| dir.join("AppData").join("Local")))
    }
    #[cfg(target_os = "macos")]
    {
        home.map(|dir| dir.join("Library").join("Application Support"))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| home.map(|dir| dir.join(".config")))
    }
}

fn default_data_path(explicit: Option<PathBuf>, filename: &str) -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from));
    let data_root = manager_data_root(home);
    resolve_default_data_path(explicit, filename, data_root.as_deref())
}

fn prepare_default_data_path(
    explicit: Option<PathBuf>,
    filename: &str,
) -> (PathBuf, Option<String>) {
    let path = default_data_path(explicit.clone(), filename);
    if explicit.is_none() {
        if let Err(error) = ensure_data_directory(&path) {
            return (path, Some(format!("创建配置目录失败：{error}")));
        }
        if let Ok(cwd) = std::env::current_dir() {
            if let Err(error) = migrate_legacy_file(&cwd.join(filename), &path) {
                return (path, Some(format!("迁移旧配置失败：{error}")));
            }
        }
    }
    (path, None)
}

fn ensure_data_directory(path: &Path) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
    }
    #[cfg(not(unix))]
    fs::create_dir_all(parent)?;
    Ok(())
}

fn migrate_legacy_file(legacy: &Path, target: &Path) -> io::Result<()> {
    if target.exists() || !legacy.is_file() {
        return Ok(());
    }
    ensure_data_directory(target)?;
    let mut source = fs::File::open(legacy)?;
    let mut destination = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)?;
    let result = (|| {
        io::copy(&mut source, &mut destination)?;
        destination.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            destination.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        io::Result::Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(target);
    }
    result
}

fn filter_cli_args<I, S>(args: I, is_macos: bool) -> Vec<std::ffi::OsString>
where
    I: IntoIterator<Item = S>,
    S: Into<std::ffi::OsString>,
{
    let mut iter = args.into_iter().map(Into::into);
    let mut filtered = Vec::new();
    if let Some(program) = iter.next() {
        filtered.push(program);
    }
    for arg in iter {
        if is_macos && arg.to_string_lossy().starts_with("-psn_") {
            continue;
        }
        filtered.push(arg);
    }
    filtered
}

impl eframe::App for ManagerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events();
        self.poll_children();
        ctx.request_repaint_after(Duration::from_millis(120));
        if self.brand_icon.is_none() {
            let icon = load_icon();
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            self.brand_icon =
                Some(ctx.load_texture("dfy-brand-icon", image, egui::TextureOptions::LINEAR));
        }

        self.draw_header(ctx);
        self.draw_navigation(ctx);
        let narrow = ctx.screen_rect().width() < 900.0;
        let horizontal_margin = if narrow { 18.0 } else { 30.0 };
        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::none()
                    .fill(COLOR_HEADER)
                    .inner_margin(Margin::symmetric(20.0, 9.0)),
            )
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                ui.painter().line_segment(
                    [rect.left_top(), rect.right_top()],
                    Stroke::new(1.0_f32, COLOR_BORDER),
                );
                ui.horizontal(|ui| {
                    let (color, icon) = match self.status_tone {
                        StatusTone::Neutral => (COLOR_BLUE, "●"),
                        StatusTone::Success => (COLOR_SUCCESS, "✓"),
                        StatusTone::Error => (COLOR_DANGER, "!"),
                        StatusTone::Progress => (COLOR_ACCENT, "●"),
                    };
                    if self.status_tone == StatusTone::Progress {
                        ui.spinner();
                    } else {
                        ui.label(RichText::new(icon).strong().color(color));
                    }
                    ui.add(egui::Label::new(RichText::new(&self.status).color(color)).wrap(true));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ctx.screen_rect().width() >= 820.0 {
                            ui.label(
                                RichText::new("本地配置 · 口令由系统安全存储保护")
                                    .small()
                                    .color(COLOR_FAINT),
                            );
                        }
                    });
                });
                ui.add_space(2.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("kanghelyu all rights reserved")
                            .small()
                            .color(COLOR_FAINT),
                    );
                });
            });
        CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(COLOR_BG)
                    .inner_margin(Margin::symmetric(horizontal_margin, 24.0)),
            )
            .show(ctx, |ui| {
                let content_width = ui.available_width().min(CONTENT_MAX_WIDTH);
                let side_margin = ((ui.available_width() - content_width) / 2.0).max(0.0);
                ui.horizontal_top(|ui| {
                    ui.add_space(side_margin);
                    ui.vertical(|ui| {
                        ui.set_width(content_width);
                        if self.page == Page::Devices {
                            let scroll_height = (ui.available_height() - 72.0).max(0.0);
                            ScrollArea::vertical()
                                .id_source("manager-page-scroll")
                                .max_height(scroll_height)
                                .auto_shrink([false, false])
                                .show(ui, |ui| self.ui_devices(ui));
                            self.quick_connect_action_bar(ui);
                        } else {
                            ScrollArea::vertical()
                                .id_source("manager-page-scroll")
                                .auto_shrink([false, false])
                                .show(ui, |ui| match self.page {
                                    Page::Agent => self.ui_agent(ui),
                                    Page::Relays => self.ui_relays(ui),
                                    Page::Displays => self.ui_displays(ui),
                                    Page::Diagnostics => self.ui_diagnostics(ui),
                                    Page::Devices => unreachable!(),
                                });
                        }
                    });
                });
            });
        self.draw_modal(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_all();
    }
}

impl ManagerApp {
    fn draw_header(&self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("header")
            .frame(
                egui::Frame::none()
                    .fill(COLOR_HEADER)
                    .inner_margin(Margin::symmetric(20.0, 11.0)),
            )
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                ui.painter().line_segment(
                    [rect.left_bottom(), rect.right_bottom()],
                    Stroke::new(1.0_f32, COLOR_BORDER),
                );
                ui.horizontal(|ui| {
                    brand_mark(ui, self.brand_icon.as_ref());
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(APP_TITLE).size(20.0).strong());
                        if ctx.screen_rect().width() >= 760.0 {
                            ui.label(
                                RichText::new("远程桌面 · 管理端")
                                    .small()
                                    .color(COLOR_MUTED),
                            );
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.agent_running() {
                            status_pill(ui, "本机可被控制", StatusPill::Success);
                            ui.add_space(8.0);
                        }
                        let viewers = self.viewer_count();
                        let label = if ctx.screen_rect().width() < 760.0 {
                            format!("{viewers} 个窗口")
                        } else {
                            format!("{viewers} 个远控窗口")
                        };
                        ui.label(RichText::new(label).small().color(COLOR_MUTED));
                    });
                });
            });
    }

    fn draw_navigation(&mut self, ctx: &egui::Context) {
        let (width, compact) = navigation_metrics(ctx.screen_rect().width());
        egui::SidePanel::left("navigation")
            .exact_width(width)
            .frame(
                egui::Frame::none()
                    .fill(COLOR_SIDEBAR)
                    .inner_margin(if compact {
                        Margin::symmetric(8.0, 18.0)
                    } else {
                        Margin::symmetric(12.0, 20.0)
                    }),
            )
            .show(ctx, |ui| {
                if !compact {
                    ui.label(RichText::new("工作台").small().strong().color(COLOR_FAINT));
                    ui.add_space(10.0);
                } else {
                    ui.add_space(4.0);
                }
                for page in [
                    Page::Devices,
                    Page::Agent,
                    Page::Relays,
                    Page::Displays,
                    Page::Diagnostics,
                ] {
                    let selected = self.page == page;
                    let text = if compact {
                        page.icon().to_string()
                    } else {
                        format!("{}   {}", page.icon(), page.label())
                    };
                    let response = ui.add_sized(
                        [width - if compact { 16.0 } else { 24.0 }, 44.0],
                        egui::Button::new(RichText::new(text).strong().color(if selected {
                            COLOR_ACCENT
                        } else {
                            COLOR_MUTED
                        }))
                        .fill(if selected {
                            COLOR_ACCENT_SOFT
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if selected {
                                COLOR_BORDER
                            } else {
                                Color32::TRANSPARENT
                            },
                        ))
                        .rounding(Rounding::same(9.0)),
                    );
                    if response.clicked() {
                        self.page = page;
                    }
                    if selected {
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                response.rect.left_top(),
                                Vec2::new(3.0, response.rect.height()),
                            ),
                            Rounding::ZERO,
                            COLOR_ACCENT,
                        );
                    }
                    if compact {
                        response.on_hover_text(page.label());
                    }
                    ui.add_space(5.0);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    ui.add_space(8.0);
                    if compact {
                        ui.label(
                            RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                                .small()
                                .color(COLOR_FAINT),
                        );
                    } else {
                        ui.label(
                            RichText::new(concat!(
                                "v",
                                env!("CARGO_PKG_VERSION"),
                                " · PolyForm NC"
                            ))
                            .small()
                            .color(COLOR_FAINT),
                        );
                        ui.label(
                            RichText::new("安全优先的远程连接")
                                .small()
                                .color(COLOR_FAINT),
                        );
                    }
                });
            });
    }

    fn ui_devices(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("快速连接").size(24.0).strong());
        ui.label(
            RichText::new("默认仅查看；中继备用时先直连，失败再走中继。")
                .small()
                .color(COLOR_MUTED),
        );
        ui.add_space(8.0);
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("连接方式");
                ui.selectable_value(&mut self.connect.use_relay, false, "直接连接");
                ui.selectable_value(&mut self.connect.use_relay, true, "中继备用");
                if self.connect.use_relay {
                    if let Some(name) = self.store.current_display() {
                        ui.label(
                            RichText::new(format!("· {name}"))
                                .small()
                                .color(COLOR_MUTED),
                        );
                    }
                }
            });
            let route_ready =
                quick_connect_route_ready(self.connect.use_relay, self.store.selected().is_some());
            ui.horizontal_wrapped(|ui| {
                ui.label("会话权限");
                ui.selectable_value(&mut self.connect.request_control, false, "仅查看");
                ui.selectable_value(&mut self.connect.request_control, true, "请求键鼠控制");
                ui.checkbox(&mut self.connect.clipboard, "请求剪贴板同步");
            });
            let mut submit_connect = false;
            form_grid(ui, "quick-connect", |ui| {
                grid_label(ui, "主机地址", "connect-addr", |ui, width| {
                    let response = ui.add_sized(
                        [width, 0.0],
                        egui::TextEdit::singleline(&mut self.connect.addr)
                            .hint_text("192.168.1.20（默认端口 21116）或粘贴“地址 密码”"),
                    );
                    if response.changed() {
                        if let Some((addr, pw)) = parse_connect_snippet(&self.connect.addr) {
                            self.connect.addr = addr;
                            self.connect.password = Secret::new(pw);
                            self.set_status(
                                "已自动填入地址和连接密码，按回车或点“连接”即可",
                                false,
                            );
                        }
                    }
                    if response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        submit_connect = true;
                    }
                });
                grid_label(ui, "会话口令", "connect-password", |ui, width| {
                    ui.horizontal(|ui| {
                        let toggle_label = if self.connect.show_password {
                            "隐藏"
                        } else {
                            "显示"
                        };
                        let response = ui.add_sized(
                            [(width - 62.0).max(120.0), 0.0],
                            egui::TextEdit::singleline(self.connect.password.get_mut())
                                .password(!self.connect.show_password)
                                .hint_text("至少 6 个字符"),
                        );
                        if response.lost_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter))
                        {
                            submit_connect = true;
                        }
                        if ui.button(toggle_label).clicked() {
                            self.connect.show_password = !self.connect.show_password;
                        }
                    });
                });
                if self.connect.use_relay {
                    grid_label(ui, "中继码", "connect-tag", |ui, width| {
                        ui.add_sized(
                            [width, 0.0],
                            egui::TextEdit::singleline(&mut self.connect.relay_tag)
                                .hint_text("对方提供的 32 位会合码"),
                        );
                    });
                }
            });
            if quick_connect_should_submit(route_ready, false, submit_connect) {
                self.connect_form();
            }
            ui.add_space(10.0);
            ui.checkbox(
                &mut self.connect.remember_password,
                "保存会话口令，下次一键连接",
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "口令由 Windows DPAPI / macOS 钥匙串 / Linux Secret Service 加密保存。",
                )
                .small()
                .color(COLOR_MUTED),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button("保存为新设备").clicked() {
                    self.set_modal(Modal::Device(DeviceForm {
                        name: self.connect.name.clone(),
                        addr: self.connect.addr.clone(),
                        use_relay: self.connect.use_relay,
                        relay_tag: self.connect.relay_tag.clone(),
                        fingerprint: self.connect.fingerprint.clone(),
                        password: Secret::new(self.connect.password.get().to_string()),
                        remember_password: self.connect.remember_password,
                        ..DeviceForm::default()
                    }));
                }
                if !self.connect.password.get().is_empty() && ui.button("清空密码").clicked() {
                    self.connect.password.clear();
                    self.set_status("连接密码已清空", false);
                }
            });
            ui.add_space(10.0);
            egui::CollapsingHeader::new("更多连接选项（备注、中继、证书指纹）")
                .default_open(!self.connect.fingerprint.is_empty())
                .show(ui, |ui| {
                    ui.add_space(8.0);
                    form_grid(ui, "quick-connect-extra", |ui| {
                        grid_label(ui, "名称（可选）", "connect-name", |ui, width| {
                            ui.add_sized(
                                [width, 0.0],
                                egui::TextEdit::singleline(&mut self.connect.name),
                            );
                        });

                        grid_label(
                            ui,
                            "证书指纹（可选）",
                            "connect-fingerprint",
                            |ui, width| {
                                ui.add_sized(
                                    [width, 0.0],
                                    egui::TextEdit::singleline(&mut self.connect.fingerprint)
                                        .hint_text("64 位 hex，用于固定校验对端"),
                                );
                            },
                        );
                        ui.end_row();
                    });
                });
        });

        ui.add_space(26.0);
        section_header(
            ui,
            "我的设备",
            "已保存的设备可直接重连；收藏与最近使用自动排序",
        );
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("＋ 添加设备").clicked() {
                    self.set_modal(Modal::Device(DeviceForm::default()));
                }
                ui.add_sized(
                    [240.0, 32.0],
                    egui::TextEdit::singleline(&mut self.search).hint_text("搜索名称或地址"),
                );
            });
        });
        ui.add_space(10.0);
        if let Some(err) = &self.book_error {
            error_banner(ui, "设备列表读取失败", err);
            ui.add_space(10.0);
        }
        let search = self.search.to_lowercase();
        let entries: Vec<DeviceEntry> = self
            .book
            .devices
            .iter()
            .filter(|entry| {
                search.is_empty()
                    || entry.name.to_lowercase().contains(&search)
                    || entry.addr.to_lowercase().contains(&search)
            })
            .cloned()
            .collect();
        if entries.is_empty() {
            if search.is_empty() {
                empty_state(
                    ui,
                    "还没有保存的设备",
                    "添加常用设备后会固定显示在这里，已保存口令的设备可直接一键连接。",
                );
            } else {
                empty_state(
                    ui,
                    "没有找到匹配的设备",
                    "试试其他名称或地址，也可以直接使用上方快速连接。",
                );
            }
        }
        for entry in entries {
            self.device_row(ui, &entry);
        }
    }

    fn quick_connect_action_bar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(5.0);
        ui.separator();
        ui.add_space(4.0);
        let route_ready =
            quick_connect_route_ready(self.connect.use_relay, self.store.selected().is_some());
        ui.horizontal_wrapped(|ui| {
            let connect_clicked = ui
                .add_enabled_ui(route_ready, |ui| {
                    ui.add_sized([128.0, 38.0], primary_button("连接"))
                })
                .inner
                .clicked();
            ui.vertical(|ui| {
                if route_ready {
                    ui.label(
                        RichText::new(if self.connect.request_control {
                            "本次请求键鼠控制"
                        } else {
                            "仅查看"
                        })
                        .strong(),
                    );
                    ui.label(
                        RichText::new("对方需单独批准；剪贴板按本次选择。")
                            .small()
                            .color(COLOR_MUTED),
                    );
                } else {
                    ui.label(RichText::new("尚未配置中继").strong());
                    ui.horizontal_wrapped(|ui| {
                        ui.label("配置并选择中继后才能连接。");
                        if ui.link("管理中继").clicked() {
                            self.page = Page::Relays;
                        }
                    });
                }
            });
            if quick_connect_should_submit(route_ready, connect_clicked, false) {
                self.connect_form();
            }
        });
    }

    fn device_row(&mut self, ui: &mut egui::Ui, entry: &DeviceEntry) {
        card(ui, |ui| {
            let compact = ui.available_width() < 660.0;
            ui.horizontal_top(|ui| {
                avatar(ui, entry.name.chars().next().unwrap_or('设'));
                ui.add_space(12.0);
                device_summary(ui, entry);
                if !compact {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("删除").clicked() {
                            self.request_confirmation(
                                "删除设备",
                                &format!("确定删除“{}”吗？", entry.name),
                                ConfirmAction::DeleteDevice(entry.id.clone()),
                            );
                        }
                        if ui.button("编辑").clicked() {
                            self.set_modal(Modal::Device(DeviceForm::from_entry(entry)));
                        }
                        let favorite = if entry.favorite {
                            "★ 已收藏"
                        } else {
                            "☆ 收藏"
                        };
                        if ui.button(favorite).clicked() {
                            self.toggle_favorite(&entry.id);
                        }
                        if ui.add(primary_button("连接")).clicked() {
                            self.connect_device(entry.id.clone());
                        }
                    });
                }
            });
            if compact {
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.add(primary_button("连接")).clicked() {
                        self.connect_device(entry.id.clone());
                    }
                    let favorite = if entry.favorite {
                        "★ 已收藏"
                    } else {
                        "☆ 收藏"
                    };
                    if ui.button(favorite).clicked() {
                        self.toggle_favorite(&entry.id);
                    }
                    if ui.button("编辑").clicked() {
                        self.set_modal(Modal::Device(DeviceForm::from_entry(entry)));
                    }
                    if ui.button("删除").clicked() {
                        self.request_confirmation(
                            "删除设备",
                            &format!("确定删除“{}”吗？", entry.name),
                            ConfirmAction::DeleteDevice(entry.id.clone()),
                        );
                    }
                });
            }
        });
        ui.add_space(10.0);
    }

    fn toggle_favorite(&mut self, id: &str) {
        if let Some(current) = self.book.get_mut(id) {
            current.favorite = !current.favorite;
            let favorite = current.favorite;
            if let Err(err) = self.book.save() {
                self.set_status(format!("保存设备失败：{err}"), true);
                return;
            }
            self.book.sort();
            self.set_status(
                if favorite {
                    "设备已收藏"
                } else {
                    "设备已取消收藏"
                },
                false,
            );
        }
    }

    fn ui_agent(&mut self, ui: &mut egui::Ui) {
        if !self.permissions_attempted {
            self.refresh_permissions();
        }
        page_header(
            ui,
            "被控端",
            "允许控制这台电脑",
            "把下方地址和会话口令告诉对方，点“开始允许控制”即可等待接入。",
        );
        let share_addr = display_agent_addr(
            &self.agent.host,
            &self.agent.port,
            &self.local_ip,
            self.local_ipv6.as_deref(),
        );
        let lan_addr = display_agent_addr(&self.agent.host, &self.agent.port, &self.local_ip, None);
        let show_lan = share_addr != lan_addr;
        let running = self.agent_running() || self.background_running;
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if running {
                    status_pill(ui, "被控端正在运行 · 可连接", StatusPill::Success);
                } else {
                    status_pill(ui, "准备就绪 · 点击下方按钮开启", StatusPill::Neutral);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new("临时会话不保存口令；后台模式使用系统安全存储加密保存")
                            .small()
                            .color(COLOR_FAINT),
                    );
                });
            });
            ui.add_space(16.0);
            egui::Frame::none()
                .fill(COLOR_SURFACE_RAISED)
                .stroke(Stroke::new(1.0_f32, COLOR_BORDER))
                .rounding(Rounding::same(10.0))
                .inner_margin(Margin::same(14.0))
                .show(ui, |ui| {
                    form_grid(ui, "agent-share-card", |ui| {
                        ui.label(
                            RichText::new(if show_lan {
                                "公网地址（异地可用）"
                            } else {
                                "本机地址"
                            })
                            .color(COLOR_MUTED),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(&share_addr)
                                    .size(18.0)
                                    .strong()
                                    .monospace()
                                    .color(COLOR_ACCENT),
                            );
                            if ui.button("复制").clicked() {
                                ui.output_mut(|output| output.copied_text = share_addr.clone());
                                self.set_status("已复制公网地址", false);
                            }
                        });
                        ui.end_row();
                        if show_lan {
                            ui.label(RichText::new("同一局域网").color(COLOR_MUTED));
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&lan_addr).monospace().color(COLOR_MUTED));
                                if ui.button("复制").clicked() {
                                    ui.output_mut(|output| output.copied_text = lan_addr.clone());
                                    self.set_status("已复制局域网地址", false);
                                }
                            });
                            ui.end_row();
                        }
                        grid_label(ui, "会话口令", "agent-password", |ui, width| {
                            ui.horizontal(|ui| {
                                let reserved = 176.0;
                                ui.add_enabled(
                                    !running,
                                    egui::TextEdit::singleline(self.agent.password.get_mut())
                                        .password(!self.agent.show_password)
                                        .hint_text("至少 6 个字符")
                                        .desired_width((width - reserved).max(120.0)),
                                );
                                if ui
                                    .add_enabled(!running, egui::Button::new("换一个"))
                                    .clicked()
                                {
                                    self.agent.password = Secret::new(generate_password());
                                }
                                let toggle_label = if self.agent.show_password {
                                    "隐藏"
                                } else {
                                    "显示"
                                };
                                if ui.button(toggle_label).clicked() {
                                    self.agent.show_password = !self.agent.show_password;
                                }
                                if ui.button("复制").clicked() {
                                    let pw = self.agent.password.get().to_string();
                                    ui.output_mut(|output| output.copied_text = pw);
                                    self.set_status("已复制连接密码", false);
                                }
                            });
                        });
                    });
                });
            ui.add_space(16.0);
            ui.horizontal_wrapped(|ui| {
                if running {
                    let label = if self.background_running {
                        "停止后台被控端"
                    } else {
                        "停止被控端"
                    };
                    if ui
                        .add_enabled(!self.host_busy, danger_button(label))
                        .clicked()
                    {
                        if self.background_running {
                            self.stop_agent();
                            self.queue_host_operation(HostOperation::Stop);
                        } else {
                            self.stop_agent();
                        }
                    }
                } else if !self.host_busy
                    && ui
                        .add_sized([164.0, 38.0], primary_button("开始允许控制"))
                        .clicked()
                {
                    if let Err(err) = self.start_agent() {
                        self.set_status(err.to_string(), true);
                    }
                }
                if ui.button("一键复制连接码").clicked() {
                    let snippet = format!("{share_addr} {}", self.agent.password.get());
                    ui.output_mut(|output| output.copied_text = snippet);
                    self.set_status("已复制连接码（地址 + 密码），在对方设备粘贴即可连接", false);
                }
            });
            ui.add_space(14.0);
            egui::CollapsingHeader::new("高级设置（端口、中继、权限、虚拟屏）")
                .default_open(self.agent.use_relay || self.agent.virtual_displays > 0)
                .show(ui, |ui| {
                    ui.add_space(8.0);
                    form_grid(ui, "agent-form", |ui| {
                        grid_label(ui, "监听地址", "agent-host", |ui, width| {
                            ui.add_enabled(
                                !running,
                                egui::TextEdit::singleline(&mut self.agent.host)
                                    .desired_width(width),
                            );
                        });
                        grid_label(ui, "端口", "agent-port", |ui, width| {
                            ui.add_enabled(
                                !running,
                                egui::TextEdit::singleline(&mut self.agent.port)
                                    .desired_width(width),
                            );
                        });
                        grid_label(ui, "中继会合 tag", "agent-tag", |ui, width| {
                            ui.add_enabled(
                                self.agent.use_relay,
                                egui::TextEdit::singleline(&mut self.agent.relay_tag)
                                    .desired_width(width),
                            );
                        });
                        ui.label("使用当前中继");
                        ui.checkbox(&mut self.agent.use_relay, "同时提供直连地址");
                        ui.end_row();
                        ui.label("虚拟显示数量");
                        ui.add(
                            egui::DragValue::new(&mut self.agent.virtual_displays)
                                .clamp_range(0..=16),
                        );
                        ui.end_row();
                        ui.label("采集虚拟显示索引");
                        ui.add_enabled(
                            self.agent.virtual_displays > 0,
                            egui::DragValue::new(&mut self.agent.virtual_monitor)
                                .clamp_range(0..=self.agent.virtual_displays.saturating_sub(1)),
                        );
                        ui.end_row();
                        ui.label("虚拟显示分辨率");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::DragValue::new(&mut self.agent.virtual_spec.width)
                                    .clamp_range(320..=8192)
                                    .prefix("宽 "),
                            );
                            ui.add(
                                egui::DragValue::new(&mut self.agent.virtual_spec.height)
                                    .clamp_range(240..=8192)
                                    .prefix("高 "),
                            );
                        });
                        ui.end_row();
                        ui.label("刷新率 / 缩放");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::DragValue::new(&mut self.agent.virtual_spec.refresh_hz)
                                    .clamp_range(24..=240)
                                    .suffix(" Hz"),
                            );
                            ui.add(
                                egui::DragValue::new(&mut self.agent.virtual_spec.dpi)
                                    .clamp_range(72..=384)
                                    .suffix(" DPI"),
                            );
                        });
                        ui.end_row();
                        ui.label("虚拟显示名称");
                        ui.add_enabled(
                            self.agent.virtual_displays > 0,
                            egui::TextEdit::singleline(&mut self.agent.virtual_spec.name_hint)
                                .desired_width(260.0),
                        );
                        ui.end_row();
                    });
                    ui.add_space(12.0);
                    ui.label(RichText::new("本次会话权限").size(15.0).strong());
                    ui.add_space(6.0);
                    ui.checkbox(&mut self.agent.allow_input, "允许远程键鼠输入");
                    ui.checkbox(&mut self.agent.allow_clipboard, "允许双向剪贴板同步");
                    ui.checkbox(&mut self.agent.audio_out, "发送本机音频");
                    ui.add_space(10.0);
                    info_callout(
                        ui,
                        "网络安全",
                        "0.0.0.0 会监听所有网卡；请在防火墙中仅允许可信网络。",
                        true,
                    );
                });
        });
        ui.add_space(14.0);
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("后台运行与自启动").size(17.0).strong());
                if self.background_running {
                    status_pill(ui, "后台被控端运行中", StatusPill::Success);
                } else {
                    status_pill(ui, "后台未运行", StatusPill::Neutral);
                }
            });
            ui.add_space(8.0);
            ui.label(
                RichText::new(
                    "关闭管理端后继续接受连接；会话口令仅加密保存在当前用户的系统安全存储中。",
                )
                .color(COLOR_MUTED),
            );
            ui.add_space(8.0);
            let mut startup = self.startup_enabled;
            if ui
                .add_enabled(
                    !self.host_busy,
                    egui::Checkbox::new(&mut startup, "当前用户登录后自动启动被控端"),
                )
                .changed()
            {
                let options = if startup {
                    match self.host_start_options() {
                        Ok(options) => Some(options),
                        Err(err) => {
                            self.set_status(err.to_string(), true);
                            None
                        }
                    }
                } else {
                    None
                };
                if !startup || options.is_some() {
                    self.stop_agent();
                    self.queue_host_operation(HostOperation::Startup {
                        enabled: startup,
                        options,
                    });
                }
            }
            ui.label(
                RichText::new(
                    "自启动发生在登录后的桌面会话，不提供登录前、锁屏或 UAC 安全桌面控制。",
                )
                .small()
                .color(COLOR_FAINT),
            );
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if self.background_running {
                    if ui
                        .add_enabled(!self.host_busy, danger_button("停止后台"))
                        .clicked()
                    {
                        self.stop_agent();
                        self.queue_host_operation(HostOperation::Stop);
                    }
                } else if !self.host_busy && ui.add(primary_button("保存并后台启动")).clicked()
                {
                    match self.host_start_options() {
                        Ok(options) => {
                            self.stop_agent();
                            self.queue_host_operation(HostOperation::Start(options));
                            if cfg!(target_os = "macos") {
                                // 与 UU 远程一致：开启被控时若系统权限缺失，立刻弹出授权提示，
                                // 用户点「打开系统设置」勾选后重启被控端即可。
                                let input_missing = self
                                    .permissions
                                    .as_ref()
                                    .is_some_and(|snapshot| snapshot.input_injection == "missing");
                                if input_missing {
                                    self.request_permissions();
                                }
                            }
                        }
                        Err(err) => self.set_status(err.to_string(), true),
                    }
                }
                if !self.host_busy && ui.button("刷新状态").clicked() {
                    self.queue_host_operation(HostOperation::Refresh);
                }
            });
        });
        ui.add_space(14.0);
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("系统权限").size(17.0).strong());
                if let Some(snapshot) = &self.permissions {
                    if snapshot.all_granted {
                        status_pill(ui, "权限齐全", StatusPill::Success);
                    } else {
                        status_pill(ui, "需要授权", StatusPill::Warning);
                    }
                } else {
                    status_pill(ui, "未检查", StatusPill::Neutral);
                }
            });
            ui.add_space(8.0);
            ui.label(
                RichText::new(
                    "macOS 要求单独允许「录屏与系统录音」和「辅助功能」：前者缺失会黑屏，后者缺失会出现“能看不能动”。",
                )
                .color(COLOR_MUTED),
            );
            ui.add_space(8.0);
            if let Some(snapshot) = &self.permissions {
                egui::Grid::new("permission_status_grid")
                    .num_columns(2)
                    .spacing([16.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("画面采集（屏幕录制）");
                        status_pill(
                            ui,
                            PermissionSnapshot::label(&snapshot.screen_capture),
                            PermissionSnapshot::tone(&snapshot.screen_capture),
                        );
                        ui.end_row();
                        ui.label("键鼠控制（辅助功能）");
                        status_pill(
                            ui,
                            PermissionSnapshot::label(&snapshot.input_injection),
                            PermissionSnapshot::tone(&snapshot.input_injection),
                        );
                        ui.end_row();
                    });
            } else {
                ui.label(RichText::new("尚未读取系统权限状态。").color(COLOR_MUTED));
            }
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("重新检查").clicked() {
                    self.refresh_permissions();
                }
                if cfg!(target_os = "macos") && ui.add(primary_button("去开启权限")).clicked()
                {
                    self.request_permissions();
                }
            });
            if !self.permissions_note.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(&self.permissions_note).color(COLOR_MUTED));
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new("授权后必须退出并重新启动被控端才会生效。")
                    .small()
                    .color(COLOR_FAINT),
            );
        });
    }

    /// 运行 `dfy permissions …` 并取回标准输出。
    fn run_permissions_cli(dfy: &Path, args: &[&str]) -> Result<String> {
        let output = Command::new(dfy)
            .args(args)
            .output()
            .with_context(|| format!("运行 {} permissions 失败", dfy.display()))?;
        if !output.status.success() {
            bail!("dfy permissions 退出码 {:?}", output.status.code());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// 读取 macOS 系统权限状态（其它平台显示为无需授权）。
    fn refresh_permissions(&mut self) {
        self.permissions_attempted = true;
        if !cfg!(target_os = "macos") {
            self.permissions = None;
            self.permissions_note = "当前系统不需要屏幕录制或辅助功能授权。".to_owned();
            return;
        }
        match Self::run_permissions_cli(&self.dfy_path, &["permissions", "--json"]) {
            Ok(text) => match PermissionSnapshot::from_json(&text) {
                Some(snapshot) => {
                    self.permissions = Some(snapshot);
                    self.permissions_note.clear();
                }
                None => {
                    self.permissions = None;
                    self.permissions_note = format!("无法解析权限输出：{}", text);
                }
            },
            Err(error) => {
                self.permissions = None;
                self.permissions_note = format!("读取系统权限失败：{error:#}");
            }
        }
    }

    /// 触发系统授权面板（屏幕录制弹窗 + 辅助功能面板）。
    fn request_permissions(&mut self) {
        match Self::run_permissions_cli(&self.dfy_path, &["permissions", "--request"]) {
            Ok(_) => {
                self.permissions_note = "已打开系统授权面板：请在「辅助功能」勾选大肥鱼远程，并确认「录屏与系统录音」已允许；授权后请退出并重新启动被控端。".to_owned();
                self.refresh_permissions();
            }
            Err(error) => self.permissions_note = format!("打开授权面板失败：{error:#}"),
        }
    }

    fn ui_relays(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "网络",
            "中继服务器",
            "使用自己的服务器跨网络连接。地址和密钥只保存在本机配置文件中。",
        );
        if let Some(err) = &self.store_error {
            error_banner(ui, "中继配置读取失败", err);
            ui.add_space(12.0);
        }
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("当前服务器").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    status_pill(
                        ui,
                        self.store
                            .current_display()
                            .as_deref()
                            .unwrap_or("尚未配置中继"),
                        if self.store.selected().is_some() {
                            StatusPill::Accent
                        } else {
                            StatusPill::Neutral
                        },
                    );
                });
            });
            ui.add_space(14.0);
            ui.separator();
            ui.add_space(14.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("选择策略");
                egui::ComboBox::from_id_source("relay-strategy")
                    .selected_text(strategy_label(self.store.selection().strategy))
                    .show_ui(ui, |ui| {
                        for strategy in [
                            SelectionStrategy::Manual,
                            SelectionStrategy::PreferredFirst,
                            SelectionStrategy::LowestLatency,
                            SelectionStrategy::AutoFailover,
                        ] {
                            if ui
                                .selectable_label(
                                    self.store.selection().strategy == strategy,
                                    strategy_label(strategy),
                                )
                                .clicked()
                            {
                                self.store.set_strategy(strategy);
                                if let Err(err) = self.store.save() {
                                    self.set_status(format!("保存策略失败：{err}"), true);
                                }
                                ui.close_menu();
                            }
                        }
                    });
                if ui
                    .add_enabled(!self.relay_testing, egui::Button::new("测试全部"))
                    .clicked()
                {
                    self.test_all_relays();
                }
                if ui.button("导入并合并").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("中继配置", &["toml"])
                        .pick_file()
                    {
                        match RelayProfileStore::load(&path)
                            .and_then(|other| self.store.import(&other, true))
                            .and_then(|count| {
                                self.store.save()?;
                                Ok(count)
                            }) {
                            Ok(count) => self.set_status(format!("已合并 {count} 台中继"), false),
                            Err(err) => self.set_status(format!("导入失败：{err}"), true),
                        }
                    }
                }
                if ui.button("导出配置").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("dfy-relay-profiles.toml")
                        .add_filter("中继配置", &["toml"])
                        .save_file()
                    {
                        match self.store.export_to_file(&path, false) {
                            Ok(()) => self.set_status("配置已导出（包含密钥，请妥善保管）", false),
                            Err(err) => self.set_status(format!("导出失败：{err}"), true),
                        }
                    }
                }
                if ui.button("导出脱敏副本").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("dfy-relay-profiles.redacted.toml")
                        .add_filter("中继配置", &["toml"])
                        .save_file()
                    {
                        match self.store.export_to_file(&path, true) {
                            Ok(()) => self.set_status("脱敏副本已导出", false),
                            Err(err) => self.set_status(format!("导出失败：{err}"), true),
                        }
                    }
                }
            });
        });

        ui.add_space(26.0);
        section_header(ui, "服务器档案", "测试延迟、指定首选并安全导出");
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("＋ 添加中继").clicked() {
                    self.set_modal(Modal::Relay(RelayForm::default()));
                }
                if self.relay_testing {
                    ui.spinner();
                    ui.label(
                        RichText::new("正在测试，请稍候…")
                            .small()
                            .color(COLOR_ACCENT),
                    );
                }
            });
        });
        ui.add_space(10.0);
        let profiles = self.store.profiles().to_vec();
        if profiles.is_empty() {
            empty_state(
                ui,
                "还没有中继服务器",
                "添加一台自己的中继后，即可在这里测试、切换和导出。",
            );
        }
        for profile in profiles {
            self.relay_row(ui, &profile);
        }
    }

    fn relay_row(&mut self, ui: &mut egui::Ui, profile: &RelayProfile) {
        card(ui, |ui| {
            let active = self
                .store
                .selected()
                .map(|selected| selected.id == profile.id)
                .unwrap_or(false);
            let compact = ui.available_width() < 720.0;
            ui.horizontal_top(|ui| {
                avatar(ui, '⇄');
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&profile.name).size(16.0).strong());
                        if active {
                            status_pill(ui, "当前", StatusPill::Success);
                        }
                        if profile.preferred {
                            status_pill(ui, "首选", StatusPill::Warning);
                        }
                    });
                    ui.label(
                        RichText::new(profile.endpoint())
                            .text_style(TextStyle::Monospace)
                            .color(COLOR_MUTED),
                    );
                    let (health, tone) = if profile.health.ok {
                        (
                            profile.health.rtt_ms.map_or_else(
                                || "可达 · 延迟未知".into(),
                                |rtt| format!("可达 · {rtt:.1} ms"),
                            ),
                            StatusPill::Success,
                        )
                    } else if profile.health.checked_at_ms == 0 {
                        ("尚未测试".into(), StatusPill::Neutral)
                    } else {
                        ("不可达".into(), StatusPill::Danger)
                    };
                    ui.add_space(5.0);
                    status_pill(ui, health, tone);
                    if !profile.health.ok && profile.health.checked_at_ms != 0 {
                        if let Some(error) = &profile.health.error {
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(RichText::new(error).small().color(COLOR_DANGER))
                                    .wrap(true),
                            );
                        }
                    }
                });
                if !compact {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("删除").clicked() {
                            self.request_confirmation(
                                "删除中继",
                                &format!("确定删除“{}”吗？", profile.name),
                                ConfirmAction::DeleteRelay(profile.id.clone()),
                            );
                        }
                        if ui.button("编辑").clicked() {
                            self.set_modal(Modal::Relay(RelayForm::from_profile(profile)));
                        }
                        if ui
                            .add_enabled(!self.relay_testing, egui::Button::new("测试"))
                            .clicked()
                        {
                            self.test_relay(profile.id.clone());
                        }
                        if ui
                            .button(if profile.preferred {
                                "取消首选"
                            } else {
                                "设为首选"
                            })
                            .clicked()
                        {
                            if let Some(current) = self.store.get_mut(&profile.id) {
                                current.preferred = !current.preferred;
                                if let Err(err) = self.store.save() {
                                    self.set_status(format!("保存失败：{err}"), true);
                                }
                            }
                        }
                        if ui
                            .add_enabled(
                                !active,
                                primary_button(if active { "正在使用" } else { "使用" }),
                            )
                            .clicked()
                        {
                            if let Err(err) = self
                                .store
                                .set_active(&profile.id)
                                .and_then(|_| self.store.save())
                            {
                                self.set_status(format!("切换失败：{err}"), true);
                            } else {
                                self.set_status(format!("已切换到 {}", profile.name), false);
                            }
                        }
                    });
                }
            });
            if compact {
                ui.add_space(14.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !active,
                            primary_button(if active { "正在使用" } else { "使用" }),
                        )
                        .clicked()
                    {
                        if let Err(err) = self
                            .store
                            .set_active(&profile.id)
                            .and_then(|_| self.store.save())
                        {
                            self.set_status(format!("切换失败：{err}"), true);
                        } else {
                            self.set_status(format!("已切换到 {}", profile.name), false);
                        }
                    }
                    if ui
                        .add_enabled(!self.relay_testing, egui::Button::new("测试"))
                        .clicked()
                    {
                        self.test_relay(profile.id.clone());
                    }
                    if ui
                        .button(if profile.preferred {
                            "取消首选"
                        } else {
                            "设为首选"
                        })
                        .clicked()
                    {
                        if let Some(current) = self.store.get_mut(&profile.id) {
                            current.preferred = !current.preferred;
                            if let Err(err) = self.store.save() {
                                self.set_status(format!("保存失败：{err}"), true);
                            }
                        }
                    }
                    if ui.button("编辑").clicked() {
                        self.set_modal(Modal::Relay(RelayForm::from_profile(profile)));
                    }
                    if ui.button("删除").clicked() {
                        self.request_confirmation(
                            "删除中继",
                            &format!("确定删除“{}”吗？", profile.name),
                            ConfirmAction::DeleteRelay(profile.id.clone()),
                        );
                    }
                });
            }
        });
        ui.add_space(10.0);
    }

    fn ui_displays(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "桌面",
            "虚拟显示",
            "创建独立的远程桌面。Windows 需要 IddCx 驱动，Linux 使用隔离 Xvfb。",
        );
        let available = self
            .display_backend
            .as_ref()
            .is_some_and(|backend| backend.is_available());
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("新建虚拟显示").size(17.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    status_pill(
                        ui,
                        if available {
                            "后端可用"
                        } else {
                            "后端不可用"
                        },
                        if available {
                            StatusPill::Success
                        } else {
                            StatusPill::Warning
                        },
                    );
                });
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new("先设置分辨率与缩放，再创建一块新的虚拟桌面。")
                    .small()
                    .color(COLOR_MUTED),
            );
            ui.add_space(16.0);
            form_grid(ui, "display-form", |ui| {
                grid_label(ui, "名称", "display-name", |ui, width| {
                    ui.add_sized(
                        [width, 0.0],
                        egui::TextEdit::singleline(&mut self.display_draft.name)
                            .hint_text("dfy-virtual"),
                    );
                });
                grid_label(ui, "分辨率", "display-size", |ui, width| {
                    ui.horizontal(|ui| {
                        let field_width = ((width - 24.0) / 2.0).clamp(64.0, 140.0);
                        ui.add_sized(
                            [field_width, 0.0],
                            egui::TextEdit::singleline(&mut self.display_draft.width),
                        );
                        ui.label("×");
                        ui.add_sized(
                            [field_width, 0.0],
                            egui::TextEdit::singleline(&mut self.display_draft.height),
                        );
                    });
                });
                grid_label(ui, "刷新率", "display-refresh", |ui, width| {
                    ui.add_sized(
                        [width.min(120.0), 0.0],
                        egui::TextEdit::singleline(&mut self.display_draft.refresh),
                    );
                });
                ui.label("Hz");
                ui.end_row();
                grid_label(ui, "DPI", "display-dpi", |ui, width| {
                    ui.add_sized(
                        [width.min(120.0), 0.0],
                        egui::TextEdit::singleline(&mut self.display_draft.dpi),
                    );
                });
                ui.label("96 = 100% 缩放");
                ui.end_row();
            });
            ui.add_space(16.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        available && !self.display_busy,
                        primary_button("创建虚拟显示"),
                    )
                    .clicked()
                {
                    self.create_display();
                }
                if ui
                    .add_enabled(!self.display_busy, egui::Button::new("刷新列表"))
                    .clicked()
                {
                    self.refresh_displays();
                }
                if self.display_busy {
                    ui.spinner();
                    ui.label(RichText::new("正在处理…").small().color(COLOR_ACCENT));
                }
            });
        });
        if let Some(err) = &self.display_error {
            ui.add_space(12.0);
            error_banner(ui, "虚拟显示暂不可用", err);
        }

        ui.add_space(26.0);
        section_header(ui, "现有显示", "查看状态、应用参数或删除虚拟桌面");
        ui.add_space(12.0);
        if self.displays.is_empty() {
            if self.display_busy {
                loading_state(ui, "正在读取虚拟显示", "正在与本机显示后端通信，请稍候。");
            } else if self.display_error.is_none() {
                empty_state(
                    ui,
                    "没有虚拟显示",
                    "可以在上方创建一块，也可以让被控端在启动时自动创建。",
                );
            }
        }
        let displays = self.displays.clone();
        let capabilities = self
            .display_backend
            .as_ref()
            .map_or(0, |backend| backend.capabilities());
        let dynamic = capabilities & capability::DYNAMIC_MODES != 0;
        let resizable = capabilities & (capability::DYNAMIC_MODES | capability::GEOMETRY) != 0;
        for display in displays {
            card(ui, |ui| {
                let compact = ui.available_width() < 660.0;
                ui.horizontal_top(|ui| {
                    avatar(ui, '▤');
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("显示 #{}", display.id))
                                    .size(16.0)
                                    .strong(),
                            );
                            status_pill(
                                ui,
                                if display.attached {
                                    if dfy_vdisplay::platform_name() == "linux" {
                                        "独立桌面就绪"
                                    } else {
                                        "已连接桌面"
                                    }
                                } else {
                                    "未连接桌面"
                                },
                                if display.attached {
                                    StatusPill::Success
                                } else {
                                    StatusPill::Neutral
                                },
                            );
                        });
                        if !display.spec.name_hint.trim().is_empty() {
                            ui.label(RichText::new(&display.spec.name_hint).color(COLOR_MUTED));
                        }
                        ui.label(
                            RichText::new(format!(
                                "{}×{} · {} Hz · {} DPI",
                                display.spec.width,
                                display.spec.height,
                                display.spec.refresh_hz,
                                display.spec.dpi
                            ))
                            .text_style(TextStyle::Monospace)
                            .color(COLOR_MUTED),
                        );
                    });
                    if !compact {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("删除").clicked() {
                                self.request_confirmation(
                                    "删除虚拟显示",
                                    &format!("确定删除显示 #{} 吗？", display.id),
                                    ConfirmAction::DestroyDisplay(display.id),
                                );
                            }
                            if ui
                                .add_enabled(
                                    resizable && !self.display_busy,
                                    egui::Button::new("应用上方参数"),
                                )
                                .clicked()
                            {
                                self.update_display(&display, dynamic);
                            }
                            if !resizable {
                                ui.label(
                                    RichText::new("不支持动态修改").small().color(COLOR_FAINT),
                                );
                            } else if !dynamic {
                                ui.label(
                                    RichText::new("仅调整分辨率；刷新率/DPI 固定")
                                        .small()
                                        .color(COLOR_FAINT),
                                );
                            }
                        });
                    }
                });
                if compact {
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                resizable && !self.display_busy,
                                egui::Button::new("应用上方参数"),
                            )
                            .clicked()
                        {
                            self.update_display(&display, dynamic);
                        }
                        if ui.button("删除").clicked() {
                            self.request_confirmation(
                                "删除虚拟显示",
                                &format!("确定删除显示 #{} 吗？", display.id),
                                ConfirmAction::DestroyDisplay(display.id),
                            );
                        }
                        if !resizable {
                            ui.label(RichText::new("不支持动态修改").small().color(COLOR_FAINT));
                        } else if !dynamic {
                            ui.label(RichText::new("仅调整分辨率").small().color(COLOR_FAINT));
                        }
                    });
                }
            });
            ui.add_space(10.0);
        }
    }

    fn ui_diagnostics(&mut self, ui: &mut egui::Ui) {
        page_header(
            ui,
            "系统",
            "诊断",
            "快速确认可执行文件、配置目录、中继和虚拟显示后端的状态。",
        );
        self.refresh_activity_count();
        let healthy = self.diagnostics.iter().filter(|item| item.ok).count();
        let total = self.diagnostics.len();
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!("{healthy} / {total}"))
                            .size(26.0)
                            .strong()
                            .color(if healthy == total {
                                COLOR_SUCCESS
                            } else {
                                COLOR_WARNING
                            }),
                    );
                    ui.label(RichText::new("项检查通过").small().color(COLOR_MUTED));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("重新检查").clicked() {
                        self.refresh_diagnostics();
                    }
                    status_pill(
                        ui,
                        if healthy == total {
                            "一切就绪"
                        } else {
                            "部分项目需关注"
                        },
                        if healthy == total {
                            StatusPill::Success
                        } else {
                            StatusPill::Warning
                        },
                    );
                });
            });
            ui.add_space(12.0);
            let ratio = if total == 0 {
                0.0
            } else {
                healthy as f32 / total as f32
            };
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 3.0, COLOR_SURFACE_RAISED);
            if ratio > 0.0 {
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(
                        rect.min,
                        Vec2::new(rect.width() * ratio, rect.height()),
                    ),
                    3.0,
                    if healthy == total {
                        COLOR_SUCCESS
                    } else {
                        COLOR_WARNING
                    },
                );
            }
        });

        ui.add_space(24.0);
        section_header(ui, "检查结果", "只读取本机状态，不会启动远控会话");
        ui.add_space(12.0);
        for diagnostic in &self.diagnostics {
            card(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let color = if diagnostic.ok {
                        COLOR_SUCCESS
                    } else {
                        COLOR_WARNING
                    };
                    icon_badge(
                        ui,
                        if diagnostic.ok { "✓" } else { "!" },
                        color,
                        if diagnostic.ok {
                            COLOR_ACCENT_SOFT
                        } else {
                            Color32::from_rgb(55, 43, 31)
                        },
                    );
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(&diagnostic.name).strong());
                            status_pill(
                                ui,
                                if diagnostic.ok { "正常" } else { "需关注" },
                                if diagnostic.ok {
                                    StatusPill::Success
                                } else {
                                    StatusPill::Warning
                                },
                            );
                        });
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(RichText::new(&diagnostic.detail).color(COLOR_MUTED))
                                .wrap(true),
                        );
                    });
                });
            });
            ui.add_space(10.0);
        }

        ui.add_space(16.0);
        section_header(ui, "活动进程", "查看由管理器启动的 Viewer 与被控端");
        ui.add_space(12.0);
        if self.children.is_empty() {
            empty_state(
                ui,
                "当前没有活动进程",
                "启动远控窗口或被控端后，可在这里查看输出并停止进程。",
            );
        }
        let children: Vec<(u64, String, String, bool)> = self
            .children
            .iter()
            .map(|child| {
                (
                    child.id,
                    child.label.clone(),
                    if child.last_output.is_empty() {
                        format!("PID {}", child.child.id())
                    } else {
                        child.last_output.clone()
                    },
                    child.stop.is_closing(),
                )
            })
            .collect();
        for (id, label, detail, closing) in children {
            card(ui, |ui| {
                let compact = ui.available_width() < 600.0;
                ui.horizontal_top(|ui| {
                    status_pill(
                        ui,
                        if closing { "关闭中" } else { "运行中" },
                        if closing {
                            StatusPill::Warning
                        } else {
                            StatusPill::Success
                        },
                    );
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(label).strong());
                        ui.add(
                            egui::Label::new(RichText::new(detail).color(COLOR_MUTED)).wrap(true),
                        );
                    });
                    if !compact {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    !closing,
                                    egui::Button::new(if closing {
                                        "正在关闭…"
                                    } else {
                                        "停止"
                                    }),
                                )
                                .clicked()
                            {
                                self.stop_child(id);
                            }
                        });
                    }
                });
                if compact {
                    ui.add_space(10.0);
                    if ui
                        .add_enabled(
                            !closing,
                            egui::Button::new(if closing { "正在关闭…" } else { "停止" }),
                        )
                        .clicked()
                    {
                        self.stop_child(id);
                    }
                }
            });
            ui.add_space(10.0);
        }
    }

    fn refresh_activity_count(&mut self) {
        if let Some(diagnostic) = self
            .diagnostics
            .iter_mut()
            .find(|diagnostic| diagnostic.name == "活动子进程")
        {
            diagnostic.detail = format!("{} 个 Viewer / Agent 正在运行", self.children.len());
        }
    }

    fn draw_modal(&mut self, ctx: &egui::Context) {
        let modal = std::mem::replace(&mut self.modal, Modal::None);
        let mut keep_open = true;
        match modal {
            Modal::None => {}
            Modal::Device(mut form) => {
                let title = if form.id.is_some() {
                    "编辑设备"
                } else {
                    "添加设备"
                };
                egui::Window::new(title)
                    .id(egui::Id::new("device-modal"))
                    .collapsible(false)
                    .resizable(false)
                    .default_width(500.0)
                    .frame(modal_frame())
                    .show(ctx, |ui| {
                        ui.label(
                            RichText::new(
                                "保存常用地址与安全选项；会话口令仅保存在系统安全存储中。",
                            )
                            .color(COLOR_MUTED),
                        );
                        ui.add_space(16.0);
                        form_grid(ui, "device-form", |ui| {
                            grid_label(ui, "名称", "device-name", |ui, width| {
                                ui.add_sized(
                                    [width, 0.0],
                                    egui::TextEdit::singleline(&mut form.name),
                                );
                            });
                            grid_label(ui, "地址", "device-addr", |ui, width| {
                                ui.add_sized(
                                    [width, 0.0],
                                    egui::TextEdit::singleline(&mut form.addr)
                                        .hint_text("192.168.1.20:21116"),
                                );
                            });
                            grid_label(ui, "会话口令", "device-password", |ui, width| {
                                ui.add_sized(
                                    [width, 0.0],
                                    egui::TextEdit::singleline(form.password.get_mut())
                                        .password(true)
                                        .hint_text(if form.id.is_some() {
                                            "留空保留已保存口令"
                                        } else {
                                            "至少 6 个字符"
                                        }),
                                );
                            });
                            ui.label("保存会话口令");
                            ui.checkbox(&mut form.remember_password, "下次一键连接");
                            ui.end_row();
                            grid_label(ui, "中继 tag", "device-tag", |ui, width| {
                                ui.add_enabled(
                                    form.use_relay,
                                    egui::TextEdit::singleline(&mut form.relay_tag)
                                        .desired_width(width)
                                        .hint_text("32 位十六进制字符"),
                                );
                            });
                            ui.label("使用中继");
                            ui.checkbox(&mut form.use_relay, "");
                            ui.end_row();
                            grid_label(
                                ui,
                                "证书指纹（可选）",
                                "device-fingerprint",
                                |ui, width| {
                                    ui.add_sized(
                                        [width, 0.0],
                                        egui::TextEdit::singleline(&mut form.fingerprint)
                                            .hint_text("64 位十六进制字符"),
                                    );
                                },
                            );
                            ui.label("收藏");
                            ui.checkbox(&mut form.favorite, "");
                            ui.end_row();
                        });
                        if let Some(error) = &self.modal_error {
                            ui.add_space(12.0);
                            error_banner(ui, "无法保存", error);
                        }
                        ui.add_space(18.0);
                        ui.separator();
                        ui.add_space(12.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("取消").clicked() {
                                keep_open = false;
                            }
                            if ui.add(primary_button("保存设备")).clicked() {
                                match self.save_device_form(&form) {
                                    Ok(()) => keep_open = false,
                                    Err(err) => self.set_status(err.to_string(), true),
                                }
                            }
                        });
                    });
                if keep_open {
                    self.modal = Modal::Device(form);
                }
            }
            Modal::ConnectDevice(mut state) => {
                egui::Window::new(format!("连接到 {}", state.name))
                    .id(egui::Id::new("connect-device-modal"))
                    .collapsible(false)
                    .resizable(false)
                    .default_width(420.0)
                    .frame(modal_frame())
                    .show(ctx, |ui| {
                        ui.label(RichText::new(&state.addr).monospace().color(COLOR_MUTED));
                        ui.add_space(12.0);
                        let mut submit = false;
                        ui.horizontal(|ui| {
                            let response = ui.add_sized(
                                [300.0, 0.0],
                                egui::TextEdit::singleline(state.password.get_mut())
                                    .password(!state.show_password)
                                    .hint_text("输入对方连接密码（不少于 6 位）"),
                            );
                            if !state.focus_requested {
                                response.request_focus();
                                state.focus_requested = true;
                            }
                            if response.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter))
                            {
                                submit = true;
                            }
                            if ui
                                .button(if state.show_password {
                                    "隐藏"
                                } else {
                                    "显示"
                                })
                                .clicked()
                            {
                                state.show_password = !state.show_password;
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("会话权限");
                            ui.selectable_value(&mut state.request_control, false, "仅查看");
                            ui.selectable_value(&mut state.request_control, true, "请求键鼠控制");
                        });
                        ui.checkbox(&mut state.clipboard, "请求剪贴板同步");
                        ui.label(
                            RichText::new("控制与剪贴板均需对端单独授权。")
                                .small()
                                .color(COLOR_MUTED),
                        );
                        ui.checkbox(&mut state.remember_password, "保存会话口令，下次一键连接");
                        if let Some(error) = &self.modal_error {
                            ui.add_space(12.0);
                            error_banner(ui, "无法连接", error);
                        }
                        ui.add_space(18.0);
                        ui.separator();
                        ui.add_space(12.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("取消").clicked() {
                                keep_open = false;
                            }
                            if ui.add(primary_button("连接")).clicked() || submit {
                                let pw = Zeroizing::new(state.password.get().to_string());
                                let request_control = std::mem::take(&mut state.request_control);
                                let clipboard = std::mem::take(&mut state.clipboard);
                                match self.connect_saved_with_password(
                                    &state.device_id,
                                    &pw,
                                    state.remember_password,
                                    request_control,
                                    clipboard,
                                ) {
                                    Ok(()) => keep_open = false,
                                    Err(err) => self.set_status(err.to_string(), true),
                                }
                            }
                        });
                    });
                if keep_open {
                    self.modal = Modal::ConnectDevice(state);
                }
            }
            Modal::Relay(mut form) => {
                let title = if form.id.is_some() {
                    "编辑中继"
                } else {
                    "添加中继"
                };
                egui::Window::new(title)
                    .id(egui::Id::new("relay-modal"))
                    .collapsible(false)
                    .resizable(false)
                    .default_width(520.0)
                    .frame(modal_frame())
                    .show(ctx, |ui| {
                        ui.label(
                            RichText::new("配置你自己的中继服务器。密钥只保存在本机，不会上传。")
                                .color(COLOR_MUTED),
                        );
                        ui.add_space(16.0);
                        form_grid(ui, "relay-form", |ui| {
                            grid_label(ui, "名称", "relay-name", |ui, width| {
                                ui.add_sized(
                                    [width, 0.0],
                                    egui::TextEdit::singleline(&mut form.name),
                                );
                            });
                            grid_label(ui, "档案 ID", "relay-id", |ui, width| {
                                ui.add_enabled(
                                    form.id.is_none(),
                                    egui::TextEdit::singleline(&mut form.profile_id)
                                        .desired_width(width)
                                        .hint_text("留空自动生成"),
                                );
                            });
                            ui.end_row();
                            grid_label(ui, "主机地址", "relay-host", |ui, width| {
                                ui.add_sized(
                                    [width, 0.0],
                                    egui::TextEdit::singleline(&mut form.host)
                                        .hint_text("relay.example.com 或 IP"),
                                );
                            });
                            grid_label(ui, "端口", "relay-port", |ui, width| {
                                ui.add_sized(
                                    [width.min(120.0), 0.0],
                                    egui::TextEdit::singleline(&mut form.port),
                                );
                            });
                            ui.end_row();
                            grid_label(ui, "中继密钥", "relay-key", |ui, width| {
                                ui.add_sized(
                                    [width, 0.0],
                                    egui::TextEdit::singleline(form.key.get_mut())
                                        .password(true)
                                        .hint_text(if form.id.is_some() {
                                            "留空保留原密钥"
                                        } else {
                                            "hex:… / base64:…"
                                        }),
                                );
                            });
                            ui.label("只显示为掩码");
                            ui.end_row();
                            grid_label(ui, "区域（可选）", "relay-region", |ui, width| {
                                ui.add_sized(
                                    [width, 0.0],
                                    egui::TextEdit::singleline(&mut form.region),
                                );
                            });
                            grid_label(ui, "优先级", "relay-priority", |ui, width| {
                                ui.add_sized(
                                    [width.min(120.0), 0.0],
                                    egui::TextEdit::singleline(&mut form.priority),
                                );
                            });
                            ui.end_row();
                            ui.label("TLS 策略");
                            egui::ComboBox::from_id_source("relay-tls")
                                .selected_text(form.tls.as_str())
                                .show_ui(ui, |ui| {
                                    for tls in [TlsMode::Auto, TlsMode::Disabled, TlsMode::Required]
                                    {
                                        if ui
                                            .selectable_label(form.tls == tls, tls.as_str())
                                            .clicked()
                                        {
                                            form.tls = tls;
                                            ui.close_menu();
                                        }
                                    }
                                });
                            ui.end_row();
                            ui.label("首选服务器");
                            ui.checkbox(&mut form.preferred, "");
                            ui.end_row();
                        });
                        if let Some(error) = &self.modal_error {
                            ui.add_space(12.0);
                            error_banner(ui, "无法保存", error);
                        }
                        ui.add_space(18.0);
                        ui.separator();
                        ui.add_space(12.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("取消").clicked() {
                                keep_open = false;
                            }
                            if ui.add(primary_button("保存中继")).clicked() {
                                match self.save_relay_form(&form) {
                                    Ok(()) => keep_open = false,
                                    Err(err) => self.set_status(err.to_string(), true),
                                }
                            }
                        });
                    });
                if keep_open {
                    self.modal = Modal::Relay(form);
                }
            }
            Modal::Confirm(confirm) => {
                egui::Window::new(&confirm.title)
                    .id(egui::Id::new("confirm-modal"))
                    .collapsible(false)
                    .resizable(false)
                    .default_width(400.0)
                    .frame(modal_frame())
                    .show(ctx, |ui| {
                        ui.horizontal_top(|ui| {
                            icon_badge(ui, "!", COLOR_DANGER, COLOR_DANGER_SOFT);
                            ui.add_space(12.0);
                            ui.add(egui::Label::new(RichText::new(&confirm.message)).wrap(true));
                        });
                        if let Some(error) = &self.modal_error {
                            ui.add_space(12.0);
                            error_banner(ui, "操作失败", error);
                        }
                        ui.add_space(18.0);
                        ui.separator();
                        ui.add_space(12.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("取消").clicked() {
                                keep_open = false;
                            }
                            if ui.add(danger_button("确认删除")).clicked() {
                                match self.confirm_action(confirm.action.clone()) {
                                    Ok(()) => keep_open = false,
                                    Err(err) => self.set_status(err.to_string(), true),
                                }
                            }
                        });
                    });
                if keep_open {
                    self.modal = Modal::Confirm(confirm);
                }
            }
        }
    }
}

fn strategy_label(strategy: SelectionStrategy) -> &'static str {
    match strategy {
        SelectionStrategy::Manual => "手动指定",
        SelectionStrategy::PreferredFirst => "首选优先",
        SelectionStrategy::LowestLatency => "最低延迟",
        SelectionStrategy::AutoFailover => "自动故障切换",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusPill {
    Neutral,
    Accent,
    Success,
    Warning,
    Danger,
}

fn status_pill(ui: &mut egui::Ui, text: impl ToString, tone: StatusPill) {
    let (fill, foreground) = match tone {
        StatusPill::Neutral => (COLOR_SURFACE_RAISED, COLOR_MUTED),
        StatusPill::Accent => (COLOR_ACCENT_SOFT, COLOR_ACCENT),
        StatusPill::Success => (COLOR_ACCENT_SOFT, COLOR_SUCCESS),
        StatusPill::Warning => (Color32::from_rgb(55, 43, 31), COLOR_WARNING),
        StatusPill::Danger => (COLOR_DANGER_SOFT, COLOR_DANGER),
    };
    egui::Frame::none()
        .fill(fill)
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text.to_string())
                    .small()
                    .strong()
                    .color(foreground),
            );
        });
}

fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).strong().color(COLOR_ACCENT_INK))
        .fill(COLOR_ACCENT)
        .stroke(Stroke::new(1.0_f32, COLOR_ACCENT))
        .rounding(Rounding::same(8.0))
}

fn danger_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).strong().color(COLOR_DANGER))
        .fill(COLOR_DANGER_SOFT)
        .stroke(Stroke::new(1.0_f32, COLOR_DANGER))
        .rounding(Rounding::same(8.0))
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(COLOR_SURFACE)
        .stroke(Stroke::new(1.0_f32, COLOR_BORDER))
        .rounding(Rounding::same(14.0))
        .shadow(egui::epaint::Shadow {
            offset: Vec2::new(0.0, 5.0),
            blur: 16.0,
            spread: 0.0,
            color: Color32::from_black_alpha(28),
        })
        .inner_margin(Margin::same(18.0))
        .show(ui, add);
}

fn modal_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(COLOR_SURFACE)
        .stroke(Stroke::new(1.0_f32, COLOR_BORDER))
        .rounding(Rounding::same(16.0))
        .shadow(egui::epaint::Shadow {
            offset: Vec2::new(0.0, 18.0),
            blur: 48.0,
            spread: 0.0,
            color: Color32::from_black_alpha(110),
        })
        .inner_margin(Margin::same(22.0))
}

fn page_header(ui: &mut egui::Ui, eyebrow: &str, title: &str, description: &str) {
    ui.label(RichText::new(eyebrow).small().strong().color(COLOR_ACCENT));
    ui.add_space(3.0);
    ui.label(RichText::new(title).size(28.0).strong());
    ui.add_space(4.0);
    ui.add(egui::Label::new(RichText::new(description).color(COLOR_MUTED)).wrap(true));
    ui.add_space(22.0);
}

fn section_header(ui: &mut egui::Ui, title: &str, description: &str) {
    ui.label(RichText::new(title).size(18.0).strong());
    ui.add_space(2.0);
    ui.label(RichText::new(description).small().color(COLOR_MUTED));
}

fn empty_state(ui: &mut egui::Ui, title: &str, detail: &str) {
    egui::Frame::none()
        .fill(COLOR_SURFACE)
        .stroke(Stroke::new(1.0_f32, COLOR_BORDER))
        .rounding(Rounding::same(14.0))
        .inner_margin(Margin::same(26.0))
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                icon_badge(ui, "＋", COLOR_BLUE, COLOR_SURFACE_RAISED);
                ui.add_space(12.0);
                ui.label(RichText::new(title).size(16.0).strong());
                ui.add_space(5.0);
                ui.add(egui::Label::new(RichText::new(detail).color(COLOR_MUTED)).wrap(true));
            });
        });
}

fn loading_state(ui: &mut egui::Ui, title: &str, detail: &str) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).strong());
                ui.label(RichText::new(detail).small().color(COLOR_MUTED));
            });
        });
    });
}

fn error_banner(ui: &mut egui::Ui, title: &str, detail: &str) {
    egui::Frame::none()
        .fill(COLOR_DANGER_SOFT)
        .stroke(Stroke::new(1.0_f32, COLOR_DANGER))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::same(12.0))
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                icon_badge(ui, "!", COLOR_DANGER, Color32::from_rgb(72, 35, 43));
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).strong().color(COLOR_DANGER));
                    ui.add(egui::Label::new(RichText::new(detail).color(COLOR_TEXT)).wrap(true));
                });
            });
        });
}

fn info_callout(ui: &mut egui::Ui, title: &str, detail: &str, warning: bool) {
    let color = if warning { COLOR_WARNING } else { COLOR_BLUE };
    let fill = if warning {
        Color32::from_rgb(43, 36, 29)
    } else {
        Color32::from_rgb(23, 37, 55)
    };
    egui::Frame::none()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, COLOR_BORDER))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::same(12.0))
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                icon_badge(ui, "i", color, COLOR_SURFACE_RAISED);
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(title).strong().color(color));
                    ui.add(egui::Label::new(RichText::new(detail).color(COLOR_MUTED)).wrap(true));
                });
            });
        });
}

fn form_grid(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id)
        .num_columns(2)
        .spacing([18.0, 10.0])
        .show(ui, add);
}

fn grid_label(ui: &mut egui::Ui, label: &str, id: &str, add: impl FnOnce(&mut egui::Ui, f32)) {
    ui.label(RichText::new(label).strong().color(COLOR_MUTED));
    let width = (ui.available_width() - 8.0).clamp(120.0, 460.0);
    ui.push_id(id, |ui| add(ui, width));
    ui.end_row();
}

fn device_summary(ui: &mut egui::Ui, entry: &DeviceEntry) {
    ui.vertical(|ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&entry.name).size(16.0).strong());
            if entry.favorite {
                ui.label(RichText::new("★").color(COLOR_WARNING));
            }
            if entry.use_relay {
                status_pill(ui, "中继", StatusPill::Accent);
            }
            if !entry.fingerprint.is_empty() {
                status_pill(ui, "已固定指纹", StatusPill::Success);
            }
            if entry.credential.is_some() {
                status_pill(ui, "一键连接", StatusPill::Success);
            }
        });
        ui.label(
            RichText::new(&entry.addr)
                .text_style(TextStyle::Monospace)
                .color(COLOR_MUTED),
        );
        if entry.last_used_ms > 0 {
            ui.label(RichText::new("最近连接过").small().color(COLOR_FAINT));
        }
    });
}

fn avatar(ui: &mut egui::Ui, text: char) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(38.0), egui::Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), rect.width() / 2.0, COLOR_SURFACE_RAISED);
    ui.painter().circle_stroke(
        rect.center(),
        rect.width() / 2.0 - 0.5,
        Stroke::new(1.0_f32, COLOR_BORDER),
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        FontId::new(16.0, FontFamily::Proportional),
        COLOR_ACCENT,
    );
}

fn icon_badge(ui: &mut egui::Ui, text: &str, foreground: Color32, fill: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(15.0), fill);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        FontId::new(15.0, FontFamily::Proportional),
        foreground,
    );
}

fn brand_mark(ui: &mut egui::Ui, texture: Option<&egui::TextureHandle>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(42.0), egui::Sense::hover());
    if let Some(texture) = texture {
        ui.painter().image(
            texture.id(),
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        ui.painter()
            .circle_filled(rect.center(), rect.width() / 2.0, COLOR_ACCENT);
    }
}

fn navigation_metrics(window_width: f32) -> (f32, bool) {
    if window_width < 940.0 {
        (64.0, true)
    } else {
        (208.0, false)
    }
}

fn configure_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(COLOR_TEXT);
    visuals.panel_fill = COLOR_BG;
    visuals.window_fill = COLOR_SURFACE;
    visuals.extreme_bg_color = Color32::from_rgb(11, 19, 30);
    visuals.faint_bg_color = COLOR_SURFACE_RAISED;
    visuals.code_bg_color = Color32::from_rgb(11, 19, 30);
    visuals.hyperlink_color = COLOR_BLUE;
    visuals.warn_fg_color = COLOR_WARNING;
    visuals.error_fg_color = COLOR_DANGER;
    visuals.window_rounding = Rounding::same(16.0);
    visuals.window_stroke = Stroke::new(1.0_f32, COLOR_BORDER);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: Vec2::new(0.0, 18.0),
        blur: 48.0,
        spread: 0.0,
        color: Color32::from_black_alpha(110),
    };
    visuals.popup_shadow = visuals.window_shadow;
    visuals.menu_rounding = Rounding::same(10.0);
    visuals.widgets.noninteractive.bg_fill = COLOR_BG;
    visuals.widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.noninteractive.bg_stroke = Stroke::NONE;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, COLOR_TEXT);
    visuals.widgets.noninteractive.rounding = Rounding::same(8.0);
    visuals.widgets.inactive.bg_fill = COLOR_SURFACE_RAISED;
    visuals.widgets.inactive.weak_bg_fill = COLOR_SURFACE_RAISED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, COLOR_BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, COLOR_TEXT);
    visuals.widgets.inactive.rounding = Rounding::same(8.0);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(30, 47, 68);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(30, 47, 68);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, COLOR_ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, COLOR_TEXT);
    visuals.widgets.hovered.rounding = Rounding::same(8.0);
    visuals.widgets.active.bg_fill = COLOR_ACCENT_SOFT;
    visuals.widgets.active.weak_bg_fill = COLOR_ACCENT_SOFT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, COLOR_ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, COLOR_TEXT);
    visuals.widgets.active.rounding = Rounding::same(8.0);
    visuals.widgets.open.bg_fill = COLOR_ACCENT_SOFT;
    visuals.widgets.open.weak_bg_fill = COLOR_ACCENT_SOFT;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, COLOR_ACCENT);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, COLOR_TEXT);
    visuals.widgets.open.rounding = Rounding::same(8.0);
    visuals.selection.bg_fill = COLOR_ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0_f32, COLOR_ACCENT);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(12.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(14.5, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(27.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(12.5, FontFamily::Monospace),
    );
    style.spacing.item_spacing = Vec2::new(9.0, 9.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.window_margin = Margin::same(22.0);
    style.spacing.menu_margin = Margin::same(8.0);
    style.spacing.interact_size = Vec2::new(40.0, 30.0);
    ctx.set_style(style);
}

fn install_font_file(
    fonts: &mut FontDefinitions,
    path: &Path,
    family: FontFamily,
    index: usize,
) -> Option<String> {
    let data = fs::read(path).ok()?;
    let name = format!("manager-font-{}", fonts.font_data.len());
    fonts
        .font_data
        .insert(name.clone(), egui::FontData::from_owned(data));
    let fonts_for_family = fonts.families.entry(family).or_default();
    fonts_for_family.insert(index.min(fonts_for_family.len()), name.clone());
    Some(name)
}

fn install_fonts(ctx: &egui::Context, custom: Option<PathBuf>) {
    let mut fonts = FontDefinitions::default();
    if let Some(path) = custom {
        install_font_file(&mut fonts, &path, FontFamily::Proportional, 0);
        install_font_file(&mut fonts, &path, FontFamily::Monospace, 0);
        ctx.set_fonts(fonts);
        return;
    }

    let mut cjk_font = None;
    for path in [
        PathBuf::from(r"C:\Windows\Fonts\msyh.ttc"),
        PathBuf::from(r"C:\Windows\Fonts\simhei.ttf"),
        PathBuf::from("/System/Library/Fonts/STHeiti Medium.ttc"),
        PathBuf::from("/System/Library/Fonts/Hiragino Sans GB.ttc"),
        PathBuf::from("/System/Library/Fonts/STHeiti Light.ttc"),
        PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
        PathBuf::from("/System/Library/Fonts/Supplemental/Songti.ttc"),
        PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
    ] {
        if let Some(name) = install_font_file(&mut fonts, &path, FontFamily::Proportional, 0) {
            cjk_font = Some(name);
            break;
        }
    }
    if cjk_font.is_none() {
        // No system CJK font found (typical for a minimal Linux install without
        // fonts-noto-cjk). Fall back to the bundled Noto Sans SC subset: append it
        // so the Latin primary font keeps precedence and CJK glyphs still resolve.
        const BUNDLED_UI_FONT: &[u8] = include_bytes!("../../../assets/dfy-ui-sans.ttf");
        let name = "dfy-ui-sans-bundled".to_string();
        fonts
            .font_data
            .insert(name.clone(), egui::FontData::from_static(BUNDLED_UI_FONT));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push(name.clone());
        cjk_font = Some(name);
    }
    for path in [
        PathBuf::from(r"C:\Windows\Fonts\segoeui.ttf"),
        PathBuf::from("/System/Library/Fonts/Supplemental/Arial.ttf"),
        PathBuf::from("/System/Library/Fonts/SFNS.ttf"),
        PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"),
    ] {
        if install_font_file(&mut fonts, &path, FontFamily::Proportional, 0).is_some() {
            break;
        }
    }
    for path in [
        PathBuf::from(r"C:\Windows\Fonts\consola.ttf"),
        PathBuf::from(r"C:\Windows\Fonts\CascadiaMono.ttf"),
        PathBuf::from("/System/Library/Fonts/Menlo.ttc"),
        PathBuf::from("/System/Library/Fonts/SFNSMono.ttf"),
        PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"),
    ] {
        if install_font_file(&mut fonts, &path, FontFamily::Monospace, 0).is_some() {
            break;
        }
    }
    if let Some(cjk_name) = cjk_font {
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push(cjk_name);
    }
    ctx.set_fonts(fonts);
}

fn load_icon() -> IconData {
    const ICON_PNG: &[u8] = include_bytes!("../../../assets/icon-512.png");
    let mut decoder = png::Decoder::new(io::Cursor::new(ICON_PNG));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    if let Ok(mut reader) = decoder.read_info() {
        if let Some(size) = reader.output_buffer_size() {
            let mut buffer = vec![0u8; size];
            if let Ok(frame) = reader.next_frame(&mut buffer) {
                let bytes = &buffer[..frame.buffer_size()];
                let rgba = match frame.color_type {
                    png::ColorType::Rgba => bytes.to_vec(),
                    png::ColorType::Rgb => bytes
                        .chunks_exact(3)
                        .flat_map(|rgb| [rgb[0], rgb[1], rgb[2], 255])
                        .collect(),
                    _ => Vec::new(),
                };
                if !rgba.is_empty() {
                    return IconData {
                        rgba,
                        width: frame.width,
                        height: frame.height,
                    };
                }
            }
        }
    }
    IconData {
        rgba: vec![0; 64 * 64 * 4],
        width: 64,
        height: 64,
    }
}

/// Headless host mode used by the login item (LaunchAgent / Task Scheduler).
///
/// It reads the saved host profile, spawns `dfy agent` as a child and stays alive
/// until the login item is stopped. Running as the *app bundle's main executable*
/// matters on macOS: the child inherits the bundle's TCC identity, so the
/// Accessibility grant the user gave to the app also applies to the agent.
fn run_host_only(args: &Args, config: &Path) -> Result<()> {
    use std::io::Write as _;

    let Some((profile, secret)) = load_saved_host_profile(config)? else {
        bail!(
            "还没有保存过后台被控端配置（{}）；请先在「被控端」页保存并启动一次",
            config.display()
        );
    };
    let dfy = resolve_dfy_path(args.dfy.clone());
    let request = AgentRequest {
        host: profile.host.clone(),
        port: profile.port,
        allow_input: profile.allow_input,
        allow_clipboard: profile.allow_clipboard,
        audio_out: profile.audio_out,
        use_relay: profile.use_relay,
        relay_tag: profile.relay_tag.clone(),
        virtual_displays: profile.virtual_displays,
        virtual_monitor: profile.virtual_monitor,
        virtual_spec: profile.virtual_spec(),
    };
    let relay_id = if profile.use_relay {
        Some(profile.relay_id.as_str())
    } else {
        None
    };
    let spec = agent_command(&dfy, &request, &profile.relay_config, relay_id)?;
    let mut command = Command::new(&spec.program);
    command.args(&spec.args);
    configure_command(&mut command);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let mut child = spawn_command(&mut command)
        .with_context(|| format!("启动被控端失败：{}", dfy.display()))?;
    if let Some(mut stdin) = child.stdin.take() {
        let line = format!("{}\n", secret.get());
        if stdin.write_all(line.as_bytes()).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            bail!("写入会话口令失败");
        }
    }
    tracing::info!(port = request.port, "后台被控端已启动（无界面模式）");
    #[cfg(unix)]
    {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .context("创建后台运行时常失败")?;
        runtime.block_on(async {
            let mut terminate =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                    .context("注册 SIGTERM 处理失败")?;
            loop {
                if let Some(status) = child.try_wait().context("等待被控端退出失败")? {
                    bail!("被控端进程已退出（{status}）");
                }
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_millis(500)) => {}
                    _ = terminate.recv() => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Ok(());
                    }
                }
            }
        })?;
    }
    #[cfg(not(unix))]
    {
        let status = child.wait().context("等待被控端退出失败")?;
        if !status.success() {
            bail!("被控端进程已退出（{status}）");
        }
    }
    Ok(())
}

fn main() -> eframe::Result<()> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .try_init();
    let args = Args::parse_from(filter_cli_args(
        std::env::args_os(),
        cfg!(target_os = "macos"),
    ));
    if let Some(config) = args.host_only.clone() {
        if let Err(error) = run_host_only(&args, &config) {
            eprintln!("dfy-manager --host-only 失败：{error:#}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let font = args.font.clone();
    let app = ManagerApp::new(args);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_TITLE)
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([680.0, 520.0])
            .with_icon(load_icon()),
        ..Default::default()
    };
    eframe::run_native(
        APP_TITLE,
        options,
        Box::new(move |ctx| {
            configure_style(&ctx.egui_ctx);
            install_fonts(&ctx.egui_ctx, font);
            Box::new(app) as Box<dyn eframe::App>
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "dfy-manager-{name}-{}-{}",
            std::process::id(),
            random_suffix(6)
        ))
    }

    #[test]
    fn viewer_stop_sends_one_request_and_real_exit_avoids_fallback() {
        let start = Instant::now();
        let mut state = ChildStopLifecycle::default();
        assert!(state.request(start));
        assert!(!state.request(start + Duration::from_millis(1)));
        assert!(!state.force_due(start + VIEWER_CLOSE_GRACE - Duration::from_millis(1)));
        state.mark_exited();
        assert!(!state.force_due(start + VIEWER_CLOSE_GRACE));
    }

    #[test]
    fn unresponsive_viewer_reaches_one_bounded_force_stop() {
        let start = Instant::now();
        let mut state = ChildStopLifecycle::default();
        assert!(state.request(start));
        assert!(!state.force_due(start + VIEWER_CLOSE_GRACE - Duration::from_millis(1)));
        assert!(state.force_due(start + VIEWER_CLOSE_GRACE));
        state.mark_force_sent();
        assert!(!state.force_due(start + VIEWER_CLOSE_GRACE + Duration::from_secs(1)));
    }

    #[cfg(windows)]
    #[test]
    fn command_output_captures_child_stdout() {
        // Regression: `spawn` + `wait_with_output` without `Stdio::piped` returned
        // an empty stdout, so the Host status query failed with a bare serde EOF
        // error on the first launch of a fresh profile.
        let mut command = Command::new("cmd.exe");
        command.args(["/C", "echo", "dfy-manager-status-probe"]);
        let output = command_output(&mut command).expect("run cmd.exe");
        assert!(output.status.success(), "cmd.exe failed: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("dfy-manager-status-probe"),
            "child stdout was not captured: {:?}",
            output.stdout
        );
    }

    #[cfg(windows)]
    #[test]
    fn manager_viewer_gets_private_close_channel_and_interactive_lifetime_flags() {
        let mut command = DfyCommand::new(Path::new("dfy"));
        add_manager_viewer_lifetime_args(&mut command);
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, ["--manager-close-channel", "--until-closed"]);
    }

    #[test]
    fn close_request_frame_is_distinct_from_password_stdin() {
        let mut framed_control = Vec::new();
        write_viewer_close_request(&mut framed_control).expect("write private close frame");
        assert_eq!(framed_control, [VIEWER_CLOSE_FRAME]);
        assert!(!framed_control.starts_with(b"password\n"));
    }

    #[test]
    fn device_book_roundtrip_and_order() {
        let path = temp_file("devices.toml");
        let mut book = DeviceBook::load(&path).unwrap();
        let mut favorite = DeviceEntry::new("收藏设备".into(), "127.0.0.1:21116".into());
        favorite.favorite = true;
        favorite.last_used_ms = 1;
        book.upsert(favorite);
        book.upsert(DeviceEntry::new(
            "普通设备".into(),
            "127.0.0.2:21116".into(),
        ));
        book.save().unwrap();
        let loaded = DeviceBook::load(&path).unwrap();
        assert_eq!(loaded.devices.len(), 2);
        assert_eq!(loaded.devices[0].name, "收藏设备");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn connection_matching_preserves_device_identity_across_reconnects() {
        let path = temp_file("reconnect-devices.toml");
        let mut book = DeviceBook::load(&path).unwrap();
        let original = DeviceEntry::new("我的电脑".into(), "192.168.1.20:21116".into());
        let id = original.id.clone();
        book.upsert(original);

        let matched = book
            .matching_connection("192.168.1.20:21116", false, "")
            .unwrap();
        assert_eq!(matched.id, id);
        assert!(book
            .matching_connection("192.168.1.21:21116", false, "")
            .is_none());
        assert!(book
            .matching_connection("192.168.1.20:21116", true, &"00".repeat(16))
            .is_none());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn device_book_persists_only_opaque_credential_handles() {
        let path = temp_file("credential-devices.toml");
        let mut book = DeviceBook::load(&path).unwrap();
        let mut entry = DeviceEntry::new("安全设备".into(), "127.0.0.1:21116".into());
        entry.credential = Some("opaque-system-secret-handle".into());
        book.upsert(entry);
        book.save().unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("opaque-system-secret-handle"));
        assert!(!text.contains("password"));
        assert!(!text.contains("会话口令"));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn background_save_command_forwards_settings_without_exposing_password() {
        let request = AgentRequest {
            host: "192.168.1.20".into(),
            port: 32116,
            allow_input: true,
            allow_clipboard: true,
            audio_out: false,
            use_relay: true,
            relay_tag: "00112233445566778899aabbccddeeff".into(),
            virtual_displays: 1,
            virtual_monitor: 2,
            virtual_spec: VirtualDisplaySpec::new(2560, 1440, 75, 120, "-screen"),
        };
        let command = host_save_command(
            Path::new("dfy.exe"),
            Path::new("profiles with spaces/dfy-host.toml"),
            &request,
            Path::new("relay profiles/relay.toml"),
            Some("-relay"),
        )
        .unwrap();
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        for expected in [
            "--host=192.168.1.20",
            "--port=32116",
            "--virtual-displays=1",
            "--virtual-monitor=2",
            "--virtual-width=2560",
            "--virtual-height=1440",
            "--virtual-refresh-hz=75",
            "--virtual-dpi=120",
            "--virtual-name=-screen",
            "--relay-profile=-relay",
            "--relay-tag=00112233445566778899aabbccddeeff",
        ] {
            assert!(
                args.iter().any(|arg| arg == expected),
                "missing {expected}: {args:?}"
            );
        }
        assert!(!args.iter().any(|arg| arg.contains("test-only-password")));
    }

    #[cfg(windows)]
    #[test]
    fn manager_restores_background_password_from_encrypted_profile() {
        let path = temp_file("background-host.toml");
        let mut profile = dfy_lifecycle::HostProfile::default();
        fs::write(&path, b"").unwrap();
        let account = hex::encode(
            blake3::hash(path.canonicalize().unwrap().to_string_lossy().as_bytes()).as_bytes(),
        );
        profile.credential =
            dfy_secrets::protect("remote.dafeiyu.host", &account, b"restored-only-7K2m").unwrap();
        dfy_lifecycle::save_profile(&path, &profile).unwrap();
        let (_, password) = load_saved_host_profile(&path).unwrap().unwrap();
        assert_eq!(password.get(), "restored-only-7K2m");
        let _ = fs::remove_file(path);
    }

    #[cfg(windows)]
    #[test]
    fn saved_device_password_roundtrips_through_dpapi_without_plaintext() {
        let path = temp_file("dpapi-devices.toml");
        let mut book = DeviceBook::load(&path).unwrap();
        let mut entry = DeviceEntry::new("本机设备".into(), "127.0.0.1:21116".into());
        let password = "test-only-9K7m2Q";
        entry.credential = Some(protect_device_password(&entry.id, password).unwrap());
        let protected = entry.credential.clone().unwrap();
        book.upsert(entry.clone());
        book.save().unwrap();

        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains(password));
        let loaded = DeviceBook::load(&path).unwrap();
        let restored = loaded.get(&entry.id).unwrap();
        assert_eq!(load_device_password(restored).unwrap().as_str(), password);

        let mut tampered = protected;
        let first = tampered.as_bytes()[0];
        tampered.replace_range(..1, if first == b'0' { "1" } else { "0" });
        let mut tampered_entry = restored.clone();
        tampered_entry.credential = Some(tampered);
        assert!(load_device_password(&tampered_entry).is_err());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn corrupted_device_book_is_not_silently_accepted() {
        let path = temp_file("broken.toml");
        fs::write(&path, "not = [valid").unwrap();
        assert!(DeviceBook::load(&path).is_err());
        let _ = fs::remove_file(path);
    }

    #[test]
    fn password_validation_matches_cli_contract() {
        assert!(validate_password("123456").is_ok());
        assert!(validate_password("12345").is_err());
        assert!(validate_password("😀😀😀").is_err());
        assert!(validate_password("éééééé").is_ok());
        assert!(validate_password("      ").is_err());
        assert!(validate_password(&"x".repeat(1025)).is_err());
        let password = generate_password();
        assert!(password.len() >= 16);
        assert!(validate_password(&password).is_ok());
    }

    #[test]
    fn normalize_addr_and_snippet_work() {
        assert_eq!(
            normalize_addr("192.168.1.20").unwrap(),
            "192.168.1.20:21116"
        );
        assert_eq!(
            normalize_addr(" 192.168.1.20:28116 ").unwrap(),
            "192.168.1.20:28116"
        );
        assert_eq!(normalize_addr("::1").unwrap(), "[::1]:21116");
        assert!(normalize_addr("").is_err());
        assert!(normalize_addr("192.168.1.20:0").is_err());
        assert!(normalize_addr("not-an-ip").is_err());

        assert_eq!(
            parse_connect_snippet("192.168.1.20 K7M9P2"),
            Some(("192.168.1.20:21116".into(), "K7M9P2".into()))
        );
        assert_eq!(
            parse_connect_snippet("192.168.1.20:28116 abc123"),
            Some(("192.168.1.20:28116".into(), "abc123".into()))
        );
        assert_eq!(parse_connect_snippet("192.168.1.20:21116"), None);
        assert_eq!(
            display_agent_addr("0.0.0.0", "21116", "192.168.1.20", None),
            "192.168.1.20:21116"
        );
        assert_eq!(
            display_agent_addr("0.0.0.0", "21116", "192.168.1.20", Some("2001:db8::20")),
            "[2001:db8::20]:21116"
        );
    }

    #[test]
    fn fresh_quick_connect_starts_view_only_with_clipboard_off() {
        let form = ConnectForm::default();
        assert!(!form.request_control);
        assert!(!form.clipboard);
    }

    #[test]
    fn viewer_command_never_puts_password_in_arguments() {
        let request = ViewerRequest {
            label: "test".into(),
            addr: "127.0.0.1:21116".into(),
            use_relay: false,
            relay_tag: String::new(),
            fingerprint: String::new(),
            clipboard: false,
            request_control: false,
            device_id: None,
        };
        let command =
            view_command(Path::new("dfy"), &request, Path::new("relay.toml"), None).unwrap();
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(args.iter().any(|arg| arg == "--password-stdin"));
        assert!(!args.iter().any(|arg| arg == "--clipboard"));
        assert!(!args.iter().any(|arg| arg == "--control"));
        assert!(!args.iter().any(|arg| arg == "--password"));
    }

    #[test]
    fn relay_connection_uses_profile_without_exposing_key() {
        let request = ViewerRequest {
            label: "test".into(),
            addr: "127.0.0.1:21116".into(),
            use_relay: true,
            relay_tag: "ab".repeat(16),
            fingerprint: String::new(),
            clipboard: false,
            request_control: false,
            device_id: None,
        };
        let command = view_command(
            Path::new("dfy"),
            &request,
            Path::new("relay.toml"),
            Some("office"),
        )
        .unwrap();
        let args: Vec<String> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--relay-profile", "office"]));
        assert!(args.iter().any(|arg| arg == "--auto-path"));
        assert!(!args.iter().any(|arg| arg == "--control"));
        assert!(!args.iter().any(|arg| arg == "--relay-key"));
    }

    #[test]
    fn session_permission_flags_are_independent_on_direct_and_relay_paths() {
        for use_relay in [false, true] {
            for request_control in [false, true] {
                for clipboard in [false, true] {
                    let request = ViewerRequest {
                        label: "test".into(),
                        addr: "127.0.0.1:21116".into(),
                        use_relay,
                        relay_tag: "ab".repeat(16),
                        fingerprint: String::new(),
                        clipboard,
                        request_control,
                        device_id: None,
                    };
                    let args: Vec<String> = view_command(
                        Path::new("dfy"),
                        &request,
                        Path::new("relay.toml"),
                        use_relay.then_some("office"),
                    )
                    .unwrap()
                    .get_args()
                    .map(|arg| arg.to_string_lossy().into_owned())
                    .collect();
                    assert_eq!(args.iter().any(|arg| arg == "--control"), request_control);
                    assert_eq!(args.iter().any(|arg| arg == "--clipboard"), clipboard);
                    assert_eq!(args.iter().any(|arg| arg == "--auto-path"), use_relay);
                }
            }
        }
    }

    #[test]
    fn explicit_control_is_forwarded_for_direct_and_relay_only() {
        for use_relay in [false, true] {
            let request = ViewerRequest {
                label: "test".into(),
                addr: "127.0.0.1:21116".into(),
                use_relay,
                relay_tag: "ab".repeat(16),
                fingerprint: String::new(),
                clipboard: false,
                request_control: true,
                device_id: None,
            };
            let relay_id = use_relay.then_some("office");
            let args: Vec<String> = view_command(
                Path::new("dfy"),
                &request,
                Path::new("relay.toml"),
                relay_id,
            )
            .unwrap()
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
            assert!(args.iter().any(|arg| arg == "--control"));
            assert_eq!(args.iter().filter(|arg| *arg == "--clipboard").count(), 0);
            assert_eq!(args.iter().any(|arg| arg == "--auto-path"), use_relay);
        }
    }

    #[test]
    fn saved_device_one_click_is_view_only_without_clipboard() {
        let entry = DeviceEntry::new("saved".into(), "127.0.0.1:21116".into());
        let request = ManagerApp::saved_device_viewer_request(&entry, false, false);
        assert!(!request.request_control);
        assert!(!request.clipboard);
        let args: Vec<String> =
            view_command(Path::new("dfy"), &request, Path::new("relay.toml"), None)
                .unwrap()
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
        assert!(!args.iter().any(|arg| arg == "--control"));
        assert!(!args.iter().any(|arg| arg == "--clipboard"));
    }

    #[test]
    fn control_opt_in_does_not_request_clipboard() {
        let request = ViewerRequest {
            label: "test".into(),
            addr: "127.0.0.1:21116".into(),
            use_relay: false,
            relay_tag: String::new(),
            fingerprint: String::new(),
            clipboard: false,
            request_control: true,
            device_id: None,
        };
        let args: Vec<String> =
            view_command(Path::new("dfy"), &request, Path::new("relay.toml"), None)
                .unwrap()
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect();
        assert!(args.iter().any(|arg| arg == "--control"));
        assert!(!args.iter().any(|arg| arg == "--clipboard"));
    }

    #[test]
    fn failed_submission_consumes_control_request_before_validation() {
        let mut form = ConnectForm {
            request_control: true,
            clipboard: true,
            ..Default::default()
        };
        let request_control = form.take_control_request();
        let clipboard = form.take_clipboard_request();
        assert!(request_control);
        assert!(clipboard);
        assert!(normalize_addr("").is_err());
        assert!(!form.request_control);
        assert!(!form.clipboard);
        assert!(!form.take_control_request());
        assert!(!form.take_clipboard_request());
    }

    #[test]
    fn missing_relay_disables_choice_and_both_submit_routes() {
        assert!(quick_connect_route_ready(false, false));
        assert!(quick_connect_route_ready(false, true));
        assert!(!quick_connect_route_ready(true, false));
        assert!(quick_connect_route_ready(true, true));
        assert!(!quick_connect_should_submit(false, true, false));
        assert!(!quick_connect_should_submit(false, false, true));
        assert!(quick_connect_should_submit(true, true, false));
        assert!(quick_connect_should_submit(true, false, true));
    }

    #[test]
    fn control_request_is_transient_and_consumed_once() {
        let mut form = ConnectForm::default();
        assert!(!form.request_control);
        assert!(!form.take_control_request());
        form.request_control = true;
        assert!(form.take_control_request());
        assert!(!form.take_control_request());
        assert!(!form.request_control);

        let entry = DeviceEntry::new("test".into(), "127.0.0.1:21116".into());
        let persisted = toml::to_string(&entry).unwrap();
        assert!(!persisted.contains("request_control"));
        assert!(!persisted.contains("clipboard"));
    }

    #[test]
    fn relay_tag_and_fingerprint_are_validated() {
        assert!(validate_relay_tag(&"ab".repeat(16)).is_ok());
        assert!(validate_relay_tag("abc").is_err());
        assert!(validate_fingerprint(&"cd".repeat(32)).is_ok());
        assert!(validate_fingerprint(&"cd".repeat(31)).is_err());
    }

    #[test]
    fn navigation_switches_to_compact_mode_before_forms_get_crowded() {
        assert_eq!(navigation_metrics(680.0), (64.0, true));
        assert_eq!(navigation_metrics(939.0), (64.0, true));
        assert_eq!(navigation_metrics(940.0), (208.0, false));
        assert_eq!(navigation_metrics(1120.0), (208.0, false));
    }

    #[test]
    fn display_draft_rejects_odd_dimensions() {
        let mut draft = DisplayDraft {
            width: "1921".into(),
            ..DisplayDraft::default()
        };
        assert!(draft.spec().is_err());
        draft.width = "1920".into();
        assert!(draft.spec().is_ok());
    }

    #[test]
    fn geometry_only_update_preserves_refresh_dpi_and_name() {
        let draft = DisplayDraft {
            refresh: "ignored".into(),
            dpi: String::new(),
            name: String::new(),
            ..DisplayDraft::default()
        };
        let current = VirtualDisplaySpec::new(1280, 720, 75, 120, "existing-desktop");
        let geometry_only = draft.spec_for_update(&current, false).unwrap();
        assert_eq!((geometry_only.width, geometry_only.height), (1920, 1080));
        assert_eq!(geometry_only.refresh_hz, 75);
        assert_eq!(geometry_only.dpi, 120);
        assert_eq!(geometry_only.name_hint, "existing-desktop");

        let dynamic = DisplayDraft::default()
            .spec_for_update(&current, true)
            .unwrap();
        assert_eq!(dynamic.refresh_hz, 60);
        assert_eq!(dynamic.dpi, 96);
        assert_eq!(dynamic.name_hint, "existing-desktop");
    }

    #[test]
    fn default_data_paths_use_a_stable_per_user_directory() {
        let windows_root = Path::new("C:/Users/tester/AppData/Local");
        let macos_root = Path::new("/Users/tester/Library/Application Support");
        let linux_root = Path::new("/home/tester/.config");

        for (root, expected) in [
            (
                windows_root,
                Path::new("C:/Users/tester/AppData/Local/Dafeiyu Remote/dfy-devices.toml"),
            ),
            (
                macos_root,
                Path::new(
                    "/Users/tester/Library/Application Support/Dafeiyu Remote/dfy-devices.toml",
                ),
            ),
            (
                linux_root,
                Path::new("/home/tester/.config/Dafeiyu Remote/dfy-devices.toml"),
            ),
        ] {
            assert_eq!(
                resolve_default_data_path(None, "dfy-devices.toml", Some(root)),
                PathBuf::from(expected)
            );
        }
        assert_eq!(
            resolve_default_data_path(
                Some(PathBuf::from("custom.toml")),
                "dfy-devices.toml",
                Some(windows_root),
            ),
            PathBuf::from("custom.toml")
        );
        assert_eq!(
            resolve_default_data_path(None, "dfy-devices.toml", None),
            PathBuf::from("dfy-devices.toml")
        );
    }

    #[test]
    fn default_data_directory_is_created_without_legacy_file() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "dfy-manager-data-root-{}-{nonce}",
            std::process::id()
        ));
        let target = root.join("Dafeiyu Remote/dfy-devices.toml");

        ensure_data_directory(&target).unwrap();
        assert!(target.parent().unwrap().is_dir());
        assert!(!target.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_data_migration_preserves_the_existing_target() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "dfy-manager-migrate-{}-{nonce}",
            std::process::id()
        ));
        let legacy = root.join("legacy/dfy-devices.toml");
        let target = root.join("user/Dafeiyu Remote/dfy-devices.toml");
        fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        fs::write(&legacy, b"version = 1\n").unwrap();

        migrate_legacy_file(&legacy, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"version = 1\n");
        fs::write(&target, b"version = 2\n").unwrap();
        migrate_legacy_file(&legacy, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"version = 2\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&target).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn filter_cli_args_drops_macos_psn_flag() {
        let filtered = filter_cli_args(
            ["dfy-manager", "-psn_0_123456", "--tab", "diagnostics"],
            true,
        );
        assert_eq!(filtered, vec!["dfy-manager", "--tab", "diagnostics"]);

        let preserved = filter_cli_args(
            ["dfy-manager", "-psn_0_123456", "--tab", "diagnostics"],
            false,
        );
        assert_eq!(
            preserved,
            vec!["dfy-manager", "-psn_0_123456", "--tab", "diagnostics"]
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_install_fonts_renders_cjk_glyphs() {
        let ctx = egui::Context::default();
        install_fonts(&ctx, None);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            ctx.fonts(|fonts| {
                let galley = fonts.layout_no_wrap(
                    "大肥鱼远程".to_owned(),
                    FontId::proportional(14.0),
                    Color32::WHITE,
                );
                assert_eq!(galley.rows.len(), 1);
                assert_eq!(galley.rows[0].glyphs.len(), 5);
                for glyph in &galley.rows[0].glyphs {
                    assert!(glyph.size.x > 0.0, "expected non-zero CJK glyph width");
                    assert_ne!(glyph.chr, '\u{FFFD}');
                }
            });
        });
    }
}
