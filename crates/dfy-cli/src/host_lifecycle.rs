// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
//! Optional desktop Host lifecycle. OS services run only after the user's login.

// Win32 process inspection and Unix setsid/kill require small, audited FFI calls.
#![allow(unsafe_code)]

use anyhow::{bail, ensure, Context, Result};
use clap::{Args, Subcommand};
use dfy_lifecycle::{load_profile, stage_profile, HostProfile};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const SERVICE: &str = "remote.dafeiyu.host";
#[cfg(windows)]
const WINDOWS_TASK: &str = "\\DafeiyuRemoteHost";
#[cfg(target_os = "linux")]
const SYSTEMD_UNIT: &str = "dfy-host.service";

/// Commands accepted by `dfy host`.
#[derive(Debug, Subcommand)]
pub enum HostAction {
    /// 加密保存 Host 配置；口令仅从标准输入读取
    Save {
        #[command(flatten)]
        options: HostSaveOptions,
    },
    /// 在当前终端运行 Host，直到 Ctrl+C 或系统服务停止
    Run,
    /// 脱离 Manager 独立后台运行，并写入日志/PID
    Start,
    /// 停止本配置的后台 Host（不会删除开机注册）
    Stop,
    /// 显示后台进程和登录自启动状态
    Status,
    /// 管理当前用户登录自启动（不是登录前服务）
    Startup {
        #[command(subcommand)]
        action: StartupAction,
    },
}

/// Login startup controls. These do not provide a pre-login or secure desktop.
#[derive(Debug, Subcommand)]
pub enum StartupAction {
    /// 注册并立即启动当前用户登录自启动
    Enable,
    /// 停止受管 Host 并移除登录自启动注册
    Disable,
    /// 查询登录自启动注册状态
    Status,
}

/// Host launch settings matching the desktop Manager's Agent controls.
#[derive(Debug, Clone, Args)]
pub struct HostSaveOptions {
    /// 监听数字 IP（默认仅本机）
    #[arg(long, default_value = "127.0.0.1")]
    pub host: String,
    /// 监听 UDP/QUIC 端口
    #[arg(long, default_value_t = 21116)]
    pub port: u16,
    /// 从标准输入读取一行会话口令（必选，口令不会进入命令行）
    #[arg(long)]
    pub password_stdin: bool,
    /// 采集显示器索引
    #[arg(long, default_value_t = 0)]
    pub monitor: u32,
    /// 独立虚拟显示数量；0 使用物理桌面
    #[arg(long, default_value_t = 0)]
    pub virtual_displays: u32,
    /// 采集虚拟显示索引
    #[arg(long, default_value_t = 0)]
    pub virtual_monitor: u32,
    /// 虚拟显示宽度（像素）
    #[arg(long, default_value_t = 1920)]
    pub virtual_width: u32,
    /// 虚拟显示高度（像素）
    #[arg(long, default_value_t = 1080)]
    pub virtual_height: u32,
    /// 虚拟显示刷新率（Hz）
    #[arg(long, default_value_t = 60)]
    pub virtual_refresh_hz: u32,
    /// 虚拟显示 DPI（96 为 100% 缩放）
    #[arg(long, default_value_t = 96)]
    pub virtual_dpi: u32,
    /// 虚拟显示名称提示
    #[arg(long, default_value = "dfy-virtual")]
    pub virtual_name: String,
    /// 目标帧率
    #[arg(long, default_value_t = 60)]
    pub fps: u32,
    /// 目标码率（kbps）
    #[arg(long, default_value_t = 8000)]
    pub bitrate_kbps: u32,
    /// 允许远程键鼠注入
    #[arg(long, default_value_t = false)]
    pub allow_input: bool,
    /// 允许剪贴板同步
    #[arg(long, default_value_t = false)]
    pub allow_clipboard: bool,
    /// 采集本机音频
    #[arg(long, default_value_t = false)]
    pub audio_out: bool,
    /// 使用中继池档案
    #[arg(long, default_value_t = false)]
    pub use_relay: bool,
    /// 中继会合 tag（16 字节 hex）
    #[arg(long, default_value = "")]
    pub relay_tag: String,
    /// 中继池档案 ID（启用中继时必填）
    #[arg(long, default_value = "")]
    pub relay_id: String,
    /// 中继池 TOML 路径
    #[arg(long, default_value = "dfy-relay-profiles.toml")]
    pub relay_config: PathBuf,
}

/// Save without ever serializing the plaintext credential.
pub fn save(config: &Path, options: HostSaveOptions) -> Result<()> {
    ensure!(
        options.password_stdin,
        "host save 必须使用 --password-stdin，禁止在命令行传口令"
    );
    let password = read_host_password()?;
    crate::credentials::SessionPassword::new(password.clone())?;
    let config = absolute_config(config)?;
    let account = hex::encode(blake3::hash(config.to_string_lossy().as_bytes()).as_bytes());
    let relay_config = if options.relay_config.is_absolute() {
        options.relay_config.clone()
    } else {
        std::env::current_dir()?.join(&options.relay_config)
    };
    let relay_config = relay_config.canonicalize().unwrap_or(relay_config);
    let mut profile = HostProfile {
        credential: "pending-validation".into(),
        host: options.host,
        port: options.port,
        monitor: options.monitor,
        virtual_displays: options.virtual_displays,
        virtual_monitor: options.virtual_monitor,
        virtual_width: options.virtual_width,
        virtual_height: options.virtual_height,
        virtual_refresh_hz: options.virtual_refresh_hz,
        virtual_dpi: options.virtual_dpi,
        virtual_name: options.virtual_name,
        fps: options.fps,
        bitrate_kbps: options.bitrate_kbps,
        allow_input: options.allow_input,
        allow_clipboard: options.allow_clipboard,
        audio_out: options.audio_out,
        use_relay: options.use_relay,
        relay_tag: options.relay_tag,
        relay_id: options.relay_id,
        relay_config,
        ..HostProfile::default()
    };
    profile.validate()?;
    save_with_secret_transaction(&config, &mut profile, &account, &password)?;
    println!(
        "Host 配置已加密保存：{}（仅当前 OS 用户可解密）",
        config.display()
    );
    Ok(())
}

/// Keep the profile and secure-store value consistent across a failed save. The
/// old value is decrypted before touching either store, and plaintext stays zeroized.
fn save_with_secret_transaction(
    config: &Path,
    profile: &mut HostProfile,
    account: &str,
    password: &Zeroizing<String>,
) -> Result<()> {
    let old_profile = match load_profile(config) {
        Ok(profile) => Some(profile),
        Err(error) => match error.downcast_ref::<std::io::Error>() {
            Some(io) if io.kind() == std::io::ErrorKind::NotFound => None,
            _ => return Err(error),
        },
    };
    let old_plaintext = old_profile
        .as_ref()
        .map(|old| -> Result<_> {
            Ok(Zeroizing::new(dfy_secrets::unprotect(
                SERVICE,
                account,
                &old.credential,
            )?))
        })
        .transpose()?;

    // Stage and fsync the validated profile before overwriting Keychain/secret-tool.
    let staged = stage_profile(config, profile)?;
    profile.credential = dfy_secrets::protect(SERVICE, account, password.as_bytes())?;
    let save_result = (|| -> Result<()> {
        staged.update(profile)?;
        staged.commit()
    })();
    if let Err(commit_error) = save_result {
        let rollback = if let Some(old_plaintext) = old_plaintext {
            (|| -> Result<()> {
                let restored = dfy_secrets::protect(SERVICE, account, old_plaintext.as_slice())?;
                #[cfg(windows)]
                let _ = &restored;
                #[cfg(not(windows))]
                ensure!(
                    restored
                        == old_profile
                            .as_ref()
                            .expect("old plaintext has a profile")
                            .credential,
                    "回滚后的凭据句柄与原档案不一致"
                );
                Ok(())
            })()
        } else {
            dfy_secrets::remove(SERVICE, account)
        };
        if let Err(rollback_error) = rollback {
            return Err(commit_error.context(format!(
                "Host 档案未提交，且凭据回滚失败：{rollback_error:#}"
            )));
        }
        return Err(commit_error.context("Host 档案未提交，已恢复原凭据"));
    }
    Ok(())
}

/// Decrypt and run the existing real Agent loop with no frame limit.
pub async fn run(config: &Path) -> Result<()> {
    let config = absolute_config(config)?;
    // `run` owns the lease for foreground, Task Scheduler, systemd and launchd runs.
    // The guard removes the record on every return only while it is still ours.
    let _pid_lease = acquire_pid_lease(&config)?;
    let profile = load_profile(&config)?;
    let account = account_for(&config)?;
    let plaintext = Zeroizing::new(dfy_secrets::unprotect(
        SERVICE,
        &account,
        &profile.credential,
    )?);
    let text = String::from_utf8(plaintext.to_vec()).context("解密后的会话口令不是 UTF-8")?;
    let password = crate::credentials::SessionPassword::new(text.into())?;
    let relay = if profile.use_relay {
        let store = dfy_relay_profiles::RelayProfileStore::load(&profile.relay_config)?;
        let relay_profile = store
            .get(&profile.relay_id)
            .context("Host 中继档案不存在")?;
        let addr = relay_profile.addr()?;
        Some(crate::relay_bridge::RelayOptions::new(
            addr,
            &profile.relay_tag,
            relay_profile.key_config(),
        )?)
    } else {
        None
    };
    let virtual_spec = profile.virtual_spec();
    Box::pin(crate::real::run_agent(crate::real::AgentOptions {
        addr: profile.socket_addr()?,
        password,
        monitor: profile.monitor,
        virtual_displays: profile.virtual_displays,
        virtual_monitor: profile.virtual_monitor,
        virtual_spec,
        fps: profile.fps,
        bitrate_kbps: profile.bitrate_kbps,
        max_frames: None,
        allow_input: profile.allow_input,
        allow_clipboard: profile.allow_clipboard,
        audio_out: profile.audio_out,
        audio_test_tone: false,
        recv_dir: None,
        relay,
        auto_path: false,
        force_switch_once: None,
        auto_initial_path: None,
        p2p: None,
        codec: crate::parse_codec(None)?,
    }))
    .await
}

/// Detach `host run`, independent of Manager's process lifetime.
pub fn start(config: &Path) -> Result<()> {
    let config = absolute_config(config)?;
    load_profile(&config)?;
    if let Some(pid) = managed_pid(&config)? {
        println!("Host 已在后台运行（PID {pid}）");
        return Ok(());
    }
    let exe = std::env::current_exe()
        .context("无法获取 dfy 可执行文件路径")?
        .canonicalize()?;
    let log_path = log_path(&config);
    let log = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .with_context(|| format!("打开 Host 日志失败：{}", log_path.display()))?;
    let null = File::open(if cfg!(windows) { "NUL" } else { "/dev/null" })?;
    let mut command = Command::new(&exe);
    command
        .arg("host")
        .arg("run")
        .arg("--config")
        .arg(&config)
        .stdin(Stdio::from(null))
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // A new session detaches terminal signals and Manager's process group.
        #[allow(unsafe_code)]
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x00000008 | 0x00000200); // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
    }
    let mut child = command.spawn().context("启动后台 Host 失败")?;
    // Never write a parent-observed PID: the child atomically claims the lease and
    // records its own full process identity before loading credentials or networking.
    let pid = wait_for_run_record(&config, &mut child)?;
    std::thread::sleep(Duration::from_millis(200));
    if let Some(status) = child.try_wait().context("检查后台 Host 进程失败")? {
        bail!(
            "Host 启动后立即退出（状态 {status}），请查看日志：{}",
            log_path.display()
        );
    }
    println!(
        "Host 已在后台启动（PID {pid}）；日志：{}",
        log_path.display()
    );
    Ok(())
}

fn wait_for_run_record(config: &Path, child: &mut std::process::Child) -> Result<u32> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match read_pid(config) {
            Ok(Some(record)) if record.pid == child.id() => {
                ensure!(
                    process_matches(&record)?,
                    "后台 Host 的 PID 记录未通过进程身份校验"
                );
                return Ok(record.pid);
            }
            Ok(Some(record)) => bail!(
                "后台 Host 启动前 PID 文件已被 PID {} 占用，拒绝覆盖",
                record.pid
            ),
            Ok(None) => {}
            // A child may have created the lease and not finished writing it yet.
            // Never replace this file from the parent, even if it remains corrupt.
            Err(_) => {}
        }
        if let Some(status) = child.try_wait().context("检查后台 Host 进程失败")? {
            bail!("Host 启动后立即退出（状态 {status}），请查看日志");
        }
        if Instant::now() >= deadline {
            bail!("等待后台 Host 写入 PID 记录超时；请检查日志且不要覆盖现有 PID 文件");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Stop only a PID whose executable/config still match this managed record.
pub fn stop(config: &Path) -> Result<()> {
    let config = absolute_config(config)?;
    if startup_registration(&config)? == Some(true) {
        startup_stop(&config)?;
    }
    stop_managed(&config)
}

fn stop_managed(config: &Path) -> Result<()> {
    let Some(record) = read_pid(config)? else {
        println!("Host 未在后台运行");
        return Ok(());
    };
    if !process_alive(record.pid) {
        remove_pid_if_unchanged(config, &record);
        println!("Host 进程已退出（PID {}）", record.pid);
        return Ok(());
    }
    ensure!(
        process_matches(&record)?,
        "PID {} 不属于此配置的 dfy Host，拒绝终止；请检查 {}",
        record.pid,
        pid_path(config).display()
    );
    terminate_record(&record)?;
    remove_pid_if_unchanged(config, &record);
    println!("Host 已停止（PID {}）", record.pid);
    Ok(())
}

/// Status is deliberately concise and never decrypts/logs credentials.
pub fn status(config: &Path, json: bool) -> Result<()> {
    let config = absolute_config(config)?;
    let pid = managed_pid(&config)?;
    let startup = startup_registration(&config)?;
    if json {
        println!(
            "{}",
            serde_json::json!({
                "running": pid.is_some(), "pid": pid, "config": config.to_string_lossy(),
                "startup_registered": startup == Some(true),
                "startup_other_config": startup == Some(false),
                "log": log_path(&config).to_string_lossy(),
                "scope": "current-user-after-login"
            })
        );
    } else {
        println!(
            "后台 Host：{}",
            pid.map(|p| format!("运行中（PID {p}）"))
                .unwrap_or_else(|| "未运行".into())
        );
        println!(
            "登录自启动：{}（仅用户登录后；非登录前服务）",
            match startup {
                Some(true) => "已注册（当前配置）",
                Some(false) => "已注册（其他配置）",
                None => "未注册",
            }
        );
        println!(
            "配置：{}\n日志：{}",
            config.display(),
            log_path(&config).display()
        );
    }
    Ok(())
}

/// Register a per-user login service and start it now.
pub fn startup_enable(config: &Path) -> Result<()> {
    let config = absolute_config(config)?;
    load_profile(&config)?;
    ensure!(
        startup_registration(&config)? != Some(false),
        "登录自启动已绑定其他配置；请先关闭该配置的自启动"
    );
    let exe = std::env::current_exe()?.canonicalize()?;
    startup_register(&exe, &config)?;
    println!("已启用当前用户登录自启动；仅在用户登录后的桌面会话运行");
    Ok(())
}

/// Stop first (preventing restart), then remove the user's registration.
pub fn startup_disable(config: &Path) -> Result<()> {
    let config = absolute_config(config)?;
    ensure!(
        startup_registration(&config)? != Some(false),
        "登录自启动绑定的是其他配置，拒绝停止或删除它"
    );
    startup_stop(&config)?;
    stop_managed(&config)?;
    startup_unregister()?;
    println!("已停止 Host 并移除当前用户登录自启动");
    Ok(())
}

/// Registration status does not claim service health or pre-login operation.
pub fn startup_status() -> Result<bool> {
    startup_registered()
}

/// Read the saved host profile and run `dfy agent` in the foreground.
///
/// The login item starts this through the app bundle so the agent inherits the
/// bundle's TCC identity. `--host-only` 与 UU Remote 的后台服务一样是无界面的：
/// 它只转发子进程的日志，收到 SIGTERM 时把子进程一起收掉。
pub fn host_only(config: &Path) -> Result<()> {
    use std::io::Write as _;

    let config = absolute_config(config)?;
    let profile = load_profile(&config)?;
    let bytes = Zeroizing::new(dfy_secrets::unprotect(
        "remote.dafeiyu.host",
        &account_for(&config)?,
        &profile.credential,
    )?);
    let password = String::from_utf8(bytes.to_vec()).context("后台会话口令格式无效")?;
    let exe = std::env::current_exe()?.canonicalize()?;
    let mut command = Command::new(&exe);
    command.arg("agent");
    command.arg("--password-stdin");
    command.arg("--host").arg(&profile.host);
    command.arg("--port").arg(profile.port.to_string());
    command
        .arg("--fps")
        .arg(profile.fps.to_string())
        .arg("--bitrate-kbps")
        .arg(profile.bitrate_kbps.to_string());
    command.arg("--monitor").arg(profile.monitor.to_string());
    if profile.virtual_displays > 0 {
        command
            .arg("--virtual-displays")
            .arg(profile.virtual_displays.to_string());
        command
            .arg("--virtual-monitor")
            .arg(profile.virtual_monitor.to_string());
        command
            .arg("--virtual-width")
            .arg(profile.virtual_width.to_string())
            .arg("--virtual-height")
            .arg(profile.virtual_height.to_string())
            .arg("--virtual-refresh-hz")
            .arg(profile.virtual_refresh_hz.to_string())
            .arg("--virtual-dpi")
            .arg(profile.virtual_dpi.to_string())
            .arg("--virtual-name")
            .arg(&profile.virtual_name);
    }
    if profile.allow_input {
        command.arg("--allow-input");
    }
    if profile.allow_clipboard {
        command.arg("--allow-clipboard");
    }
    if profile.audio_out {
        command.arg("--audio-out");
    }
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit());
    let mut child = command
        .spawn()
        .with_context(|| format!("启动被控端失败：{}", exe.display()))?;
    if let Some(mut stdin) = child.stdin.take() {
        let line = format!("{password}\n");
        if stdin.write_all(line.as_bytes()).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            bail!("写入会话口令失败");
        }
    }
    eprintln!(
        "后台被控端已启动：{}:{}（无界面模式）",
        profile.host, profile.port
    );
    #[cfg(unix)]
    {
        loop {
            if let Some(status) = child.try_wait().context("等待被控端退出失败")? {
                if status.success() {
                    return Ok(());
                }
                bail!("被控端进程已退出（{status}）");
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }
    #[cfg(not(unix))]
    {
        let status = child.wait().context("等待被控端退出失败")?;
        if !status.success() {
            bail!("被控端进程已退出（{status}）");
        }
        Ok(())
    }
}

fn account_for(config: &Path) -> Result<String> {
    Ok(hex::encode(
        blake3::hash(config.to_string_lossy().as_bytes()).as_bytes(),
    ))
}

pub(crate) fn read_host_password() -> Result<Zeroizing<String>> {
    let mut password = Zeroizing::new(String::new());
    let stdin = std::io::stdin();
    let count = stdin
        .lock()
        .take((dfy_transport::MAX_PASSWORD_BYTES + 3) as u64)
        .read_line(&mut password)?;
    ensure!(count != 0, "stdin 未提供会话口令");
    if password.ends_with('\n') {
        password.pop();
        if password.ends_with('\r') {
            password.pop();
        }
    }
    ensure!(
        password.len() <= dfy_transport::MAX_PASSWORD_BYTES,
        "会话口令超过 1024 字节上限"
    );
    Ok(password)
}

fn absolute_config(path: &Path) -> Result<PathBuf> {
    ensure!(!path.as_os_str().is_empty(), "配置路径不能为空");
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    if absolute.exists() {
        return absolute.canonicalize().map_err(Into::into);
    }
    let parent = absolute.parent().context("配置路径缺少父目录")?;
    fs::create_dir_all(parent)?;
    let parent = parent.canonicalize()?;
    Ok(parent.join(absolute.file_name().context("配置路径缺少文件名")?))
}

fn runtime_stem(config: &Path) -> String {
    // The complete filename distinguishes host.toml from host.json in one directory.
    config
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "default".into())
}

fn log_path(config: &Path) -> PathBuf {
    config.with_file_name(format!("{}.dfy-host.log", runtime_stem(config)))
}
fn pid_path(config: &Path) -> PathBuf {
    config.with_file_name(format!(".{}.dfy-host.pid", runtime_stem(config)))
}

#[derive(Debug, Serialize, Deserialize)]
struct PidRecord {
    pid: u32,
    executable: String,
    config: String,
    /// Full Windows FILETIME in 100 ns units. Old millisecond records fail closed.
    #[cfg(windows)]
    #[serde(default)]
    created_ticks: u64,
    /// Linux /proc/PID/stat field 22, plus the boot that produced those ticks.
    #[cfg(target_os = "linux")]
    #[serde(default)]
    start_ticks: Option<u64>,
    #[cfg(target_os = "linux")]
    #[serde(default)]
    boot_id: Option<String>,
    /// macOS proc_bsdinfo start seconds and microseconds.
    #[cfg(target_os = "macos")]
    #[serde(default)]
    start_time: Option<String>,
}

impl PidRecord {
    fn bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(self)?)
    }
}

struct PidLease {
    config: PathBuf,
    record: PidRecord,
}

impl Drop for PidLease {
    fn drop(&mut self) {
        remove_pid_if_unchanged(&self.config, &self.record);
    }
}

fn read_pid(config: &Path) -> Result<Option<PidRecord>> {
    let Some(bytes) = read_pid_bytes(config)? else {
        return Ok(None);
    };
    Ok(Some(parse_pid_record(&bytes)?))
}

fn read_pid_bytes(config: &Path) -> Result<Option<Vec<u8>>> {
    let path = pid_path(config);
    let file = match File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    ensure!(file.metadata()?.len() <= 8192, "PID 文件过大");
    let mut bytes = Vec::new();
    file.take(8193).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 8192, "PID 文件过大");
    Ok(Some(bytes))
}

fn parse_pid_record(bytes: &[u8]) -> Result<PidRecord> {
    let record: PidRecord = serde_json::from_slice(bytes).context("PID 文件损坏")?;
    ensure!(
        record.pid > 1 && record.pid <= i32::MAX as u32,
        "PID 文件 PID 非法"
    );
    ensure!(
        record.executable.len() <= 32768
            && record.config.len() <= 32768
            && !record.executable.contains('\0')
            && !record.config.contains('\0'),
        "PID 文件路径非法"
    );
    Ok(record)
}

fn own_pid_record(config: &Path) -> Result<PidRecord> {
    let executable = std::env::current_exe()
        .context("无法获取当前可执行文件路径")?
        .canonicalize()
        .context("无法规范化当前可执行文件路径")?;
    Ok(PidRecord {
        pid: std::process::id(),
        executable: executable.to_string_lossy().into_owned(),
        config: config.to_string_lossy().into_owned(),
        #[cfg(windows)]
        created_ticks: process_creation_ticks(std::process::id())?
            .context("无法确认当前 Host 进程完整创建时间")?,
        #[cfg(target_os = "linux")]
        start_ticks: Some(process_start_ticks(std::process::id())?),
        #[cfg(target_os = "linux")]
        boot_id: Some(linux_boot_id()?),
        #[cfg(target_os = "macos")]
        start_time: Some(process_start_time(std::process::id())?),
    })
}

fn acquire_pid_lease(config: &Path) -> Result<PidLease> {
    let path = pid_path(config);
    if let Some(bytes) = read_pid_bytes(config)? {
        let record = parse_pid_record(&bytes)?;
        if process_alive(record.pid) {
            ensure!(
                !process_matches(&record)?,
                "Host 已在运行（PID {}），拒绝覆盖 PID 文件",
                record.pid
            );
            bail!(
                "PID {} 是其他存活进程，拒绝覆盖 PID 文件 {}",
                record.pid,
                path.display()
            );
        }
        remove_pid_bytes_if_unchanged(config, &bytes);
    }
    let record = own_pid_record(config)?;
    let bytes = record.bytes()?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = match options.open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            bail!("PID 文件已被其他进程占用，拒绝覆盖：{}", path.display())
        }
        Err(error) => return Err(error.into()),
    };
    let mut written = Vec::new();
    let result = (|| -> Result<()> {
        file.write_all(&bytes)?;
        written.extend_from_slice(&bytes);
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(error) = result {
        remove_file_if_contents(&path, &written);
        return Err(error);
    }
    Ok(PidLease {
        config: config.to_path_buf(),
        record,
    })
}

fn managed_pid(config: &Path) -> Result<Option<u32>> {
    let Some(bytes) = read_pid_bytes(config)? else {
        return Ok(None);
    };
    let record = parse_pid_record(&bytes)?;
    if process_alive(record.pid) {
        ensure!(
            process_matches(&record)?,
            "PID {} 不属于此配置的 dfy Host，拒绝启动或覆盖 PID 文件",
            record.pid
        );
        Ok(Some(record.pid))
    } else {
        remove_pid_bytes_if_unchanged(config, &bytes);
        Ok(None)
    }
}

fn remove_pid_if_unchanged(config: &Path, record: &PidRecord) {
    if let Ok(bytes) = record.bytes() {
        remove_pid_bytes_if_unchanged(config, &bytes);
    }
}

fn remove_pid_bytes_if_unchanged(config: &Path, expected: &[u8]) {
    remove_file_if_contents(&pid_path(config), expected);
}

fn remove_file_if_contents(path: &Path, expected: &[u8]) {
    if fs::read(path).ok().as_deref() == Some(expected) {
        let _ = fs::remove_file(path);
    }
}

fn same_path(left: &str, right: &Path) -> bool {
    if paths_equal(Path::new(left), right) {
        return true;
    }
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => paths_equal(&left, &right),
        _ => false,
    }
}

fn paths_equal(left: &Path, right: &Path) -> bool {
    #[cfg(windows)]
    {
        windows_path_key(left) == windows_path_key(right)
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

#[cfg(windows)]
fn windows_path_key(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = text
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .unwrap_or_else(|| text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned());
    text.replace('/', "\\").to_lowercase()
}

fn process_matches(record: &PidRecord) -> Result<bool> {
    let Some(exe) = process_executable(record.pid)? else {
        return Ok(false);
    };
    if !same_path(&record.executable, Path::new(&exe)) {
        return Ok(false);
    }
    if !process_identity_matches(record)? {
        return Ok(false);
    }
    #[cfg(windows)]
    {
        let Some(command) = process_command_line(record.pid)? else {
            return Ok(false);
        };
        Ok(windows_arguments_match_config(
            &split_windows_command_line(&command)?,
            Path::new(&record.config),
        ))
    }
    #[cfg(target_os = "linux")]
    {
        let command = match fs::read(format!("/proc/{}/cmdline", record.pid)) {
            Ok(command) => command,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        ensure!(!command.is_empty(), "无法读取存活 Linux Host 的命令行");
        let args: Vec<&str> = command
            .split(|byte| *byte == 0)
            .map(|arg| std::str::from_utf8(arg).context("Linux Host 命令行不是 UTF-8"))
            .collect::<Result<_>>()?;
        Ok(unix_arguments_match_config(
            &args,
            Path::new(&record.config),
        ))
    }
    #[cfg(target_os = "macos")]
    {
        let args = process_arguments(record.pid)?;
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        Ok(unix_arguments_match_config(
            &args,
            Path::new(&record.config),
        ))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = record;
        Ok(true)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn unix_arguments_match_config(args: &[&str], config: &Path) -> bool {
    args.windows(2).any(|pair| pair == ["host", "run"])
        && args
            .windows(2)
            .any(|pair| pair[0] == "--config" && same_path(pair[1], config))
}

#[cfg(any(windows, test))]
fn windows_arguments_match_config(args: &[String], config: &Path) -> bool {
    args.windows(2).any(|pair| pair == ["host", "run"])
        && args.iter().enumerate().any(|(index, arg)| {
            (arg == "--config"
                && args
                    .get(index + 1)
                    .is_some_and(|value| same_path(value, config)))
                || arg
                    .strip_prefix("--config=")
                    .is_some_and(|value| same_path(value, config))
        })
}

/// Parse the documented Windows CommandLineToArgvW quoting rules without shell
/// evaluation. Backslashes only escape a following quote or each other.
#[cfg(any(windows, test))]
fn split_windows_command_line(command: &str) -> Result<Vec<String>> {
    let chars: Vec<char> = command.chars().collect();
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut started = false;
    let mut index = 0;
    while index < chars.len() {
        match chars[index] {
            '\\' => {
                let start = index;
                while index < chars.len() && chars[index] == '\\' {
                    index += 1;
                }
                let count = index - start;
                if index < chars.len() && chars[index] == '"' {
                    current.push_str(&"\\".repeat(count / 2));
                    if count % 2 == 1 {
                        current.push('"');
                    } else {
                        quoted = !quoted;
                    }
                    started = true;
                    index += 1;
                } else {
                    current.push_str(&"\\".repeat(count));
                    started = true;
                }
            }
            '"' => {
                quoted = !quoted;
                started = true;
                index += 1;
            }
            value if matches!(value, ' ' | '\t') && !quoted => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
                index += 1;
            }
            value => {
                current.push(value);
                started = true;
                index += 1;
            }
        }
    }
    ensure!(!quoted, "Windows Host 命令行引号不完整");
    if started {
        args.push(current);
    }
    Ok(args)
}

fn process_identity_matches(record: &PidRecord) -> Result<bool> {
    #[cfg(windows)]
    {
        Ok(record.created_ticks != 0
            && process_creation_ticks(record.pid)? == Some(record.created_ticks))
    }
    #[cfg(target_os = "linux")]
    {
        if record.start_ticks.is_none() || record.boot_id.is_none() {
            return Ok(false);
        }
        Ok(
            process_start_ticks(record.pid)? == record.start_ticks.expect("checked above")
                && linux_boot_id()? == record.boot_id.clone().expect("checked above"),
        )
    }
    #[cfg(target_os = "macos")]
    {
        if record.start_time.is_none() {
            return Ok(false);
        }
        Ok(process_start_time(record.pid)? == record.start_time.clone().expect("checked above"))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = record;
        Ok(true)
    }
}

#[cfg(unix)]
fn process_identity_alive(record: &PidRecord) -> Result<bool> {
    if !process_alive(record.pid) {
        return Ok(false);
    }
    process_identity_matches(record)
}

fn process_executable(pid: u32) -> Result<Option<String>> {
    #[cfg(target_os = "linux")]
    {
        match fs::read_link(format!("/proc/{pid}/exe")) {
            Ok(path) => Ok(Some(path.to_string_lossy().into_owned())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
    #[cfg(windows)]
    {
        let Some(handle) = open_windows_process(pid, PROCESS_QUERY_LIMITED_INFORMATION)? else {
            return Ok(None);
        };
        let mut buffer = vec![0u16; 32768];
        let mut size = buffer.len() as u32;
        let result = unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                windows::core::PWSTR(buffer.as_mut_ptr()),
                &mut size,
            )
        };
        unsafe {
            let _ = CloseHandle(handle);
        }
        if let Err(error) = result {
            if is_windows_missing_process(&error) {
                return Ok(None);
            }
            return Err(error).context("读取 Windows Host 可执行文件失败");
        }
        Ok(Some(String::from_utf16_lossy(&buffer[..size as usize])))
    }
    #[cfg(target_os = "macos")]
    {
        let mut buffer = vec![0u8; 4096];
        let length =
            unsafe { proc_pidpath(pid as i32, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
        if length <= 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::NotFound
                || error.raw_os_error() == Some(libc::ESRCH)
            {
                return Ok(None);
            }
            return Err(error).context("读取 macOS Host 可执行文件失败");
        }
        Ok(Some(
            String::from_utf8_lossy(&buffer[..length as usize]).into_owned(),
        ))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let output = Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "comm="])
            .output()?;
        ensure!(output.status.success(), "ps 查询 PID {pid} 失败");
        if output.stdout.is_empty() {
            Ok(None)
        } else {
            Ok(Some(String::from_utf8_lossy(&output.stdout).trim().into()))
        }
    }
}

#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, FILETIME, STILL_ACTIVE};
#[cfg(windows)]
use windows::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

#[cfg(windows)]
fn is_windows_missing_process(error: &windows::core::Error) -> bool {
    error.code() == ERROR_INVALID_PARAMETER.to_hresult()
}

#[cfg(windows)]
fn open_windows_process(
    pid: u32,
    access: windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS,
) -> Result<Option<windows::Win32::Foundation::HANDLE>> {
    match unsafe { OpenProcess(access, false, pid) } {
        Ok(handle) => Ok(Some(handle)),
        Err(error) if is_windows_missing_process(&error) => Ok(None),
        Err(error) => Err(error).context("打开 Windows Host 进程句柄失败"),
    }
}

#[cfg(windows)]
fn filetime_to_ticks(created: FILETIME) -> u64 {
    ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64
}

#[cfg(windows)]
fn process_creation_ticks(pid: u32) -> Result<Option<u64>> {
    let Some(handle) = open_windows_process(pid, PROCESS_QUERY_LIMITED_INFORMATION)? else {
        return Ok(None);
    };
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let result =
        unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) };
    unsafe {
        let _ = CloseHandle(handle);
    }
    if let Err(error) = result {
        if is_windows_missing_process(&error) {
            return Ok(None);
        }
        return Err(error).context("读取 Windows Host 完整创建时间失败");
    }
    Ok(Some(filetime_to_ticks(created)))
}

#[cfg(windows)]
fn process_command_line(pid: u32) -> Result<Option<String>> {
    let script = format!(
        "[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false); $c=Get-CimInstance Win32_Process -Filter 'ProcessId = {pid}' | Select-Object -ExpandProperty CommandLine; if ($null -eq $c) {{ exit 3 }}; [Console]::Write($c)"
    );
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .context("查询 Host 命令行失败")?;
    ensure!(
        output.status.success(),
        "查询 Host 命令行失败：{}",
        output.status
    );
    let mut bytes = output.stdout;
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        bytes.drain(..3);
    }
    let command = String::from_utf8(bytes).context("Windows Host 命令行不是 UTF-8")?;
    ensure!(!command.is_empty(), "Windows Host 命令行不可用");
    Ok(Some(command))
}

#[cfg(target_os = "linux")]
fn parse_proc_start_ticks(stat: &str) -> Result<u64> {
    let (_, tail) = stat
        .rsplit_once(')')
        .context("Linux /proc stat 缺少进程名结尾")?;
    let fields: Vec<&str> = tail.split_whitespace().collect();
    ensure!(fields.len() >= 20, "Linux /proc stat 字段不足");
    fields[19]
        .parse::<u64>()
        .context("Linux /proc starttime 非法")
}

#[cfg(target_os = "linux")]
fn process_start_ticks(pid: u32) -> Result<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))
        .with_context(|| format!("读取 Linux Host /proc/{pid}/stat 失败"))?;
    parse_proc_start_ticks(&stat)
}

#[cfg(target_os = "linux")]
fn linux_boot_id() -> Result<String> {
    Ok(fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .context("读取 Linux boot ID 失败")?
        .trim()
        .to_owned())
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct ProcBsdInfo {
    flags: u32,
    status: u32,
    xstatus: u32,
    pid: u32,
    ppid: u32,
    uid: u32,
    gid: u32,
    ruid: u32,
    rgid: u32,
    svuid: u32,
    svgid: u32,
    reserved: u32,
    comm: [u8; 16],
    name: [u8; 32],
    nfiles: u32,
    pgid: u32,
    pjobc: u32,
    tdev: u32,
    tpgid: u32,
    nice: i32,
    start_tvsec: u64,
    start_tvusec: u64,
}

#[cfg(target_os = "macos")]
#[link(name = "proc")]
extern "C" {
    fn proc_pidinfo(
        pid: i32,
        flavor: i32,
        arg: u64,
        buffer: *mut std::ffi::c_void,
        size: i32,
    ) -> i32;
    fn proc_pidpath(pid: i32, buffer: *mut std::ffi::c_void, size: u32) -> i32;
}

#[cfg(target_os = "macos")]
fn process_start_time(pid: u32) -> Result<String> {
    let mut info: ProcBsdInfo = unsafe { std::mem::zeroed() };
    let size = unsafe {
        proc_pidinfo(
            pid as i32,
            3, // PROC_PIDTBSDINFO
            0,
            (&mut info as *mut ProcBsdInfo).cast(),
            std::mem::size_of::<ProcBsdInfo>() as i32,
        )
    };
    if size <= 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            bail!("macOS Host PID {pid} 不存在");
        }
        return Err(error).context("读取 macOS Host 启动时间失败");
    }
    ensure!(info.pid == pid, "macOS proc_pidinfo 返回了其他 PID");
    Ok(format!("{}:{}", info.start_tvsec, info.start_tvusec))
}

#[cfg(target_os = "macos")]
fn process_arguments(pid: u32) -> Result<Vec<String>> {
    let mut mib = [libc::CTL_KERN, 49, pid as i32]; // KERN_PROCARGS2
    let mut size = 0usize;
    let result = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as u32,
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    ensure!(
        result == 0 && size > 4 && size <= 1024 * 1024,
        "无法查询 macOS Host 命令行大小"
    );
    let mut bytes = vec![0u8; size];
    let result = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            mib.len() as u32,
            bytes.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    ensure!(
        result == 0,
        "读取 macOS Host 命令行失败：{}",
        std::io::Error::last_os_error()
    );
    let argc = i32::from_ne_bytes(bytes[..4].try_into().expect("four bytes"));
    ensure!(argc > 0 && argc < 4096, "macOS Host 参数数量非法");
    let mut end = bytes[4..]
        .iter()
        .position(|byte| *byte == 0)
        .map(|relative| 4 + relative)
        .context("macOS 命令行缺少 exec 路径")?;
    let mut offset = end + 1;
    let mut args = Vec::with_capacity(argc as usize);
    for _ in 0..argc {
        end = bytes[offset..]
            .iter()
            .position(|byte| *byte == 0)
            .map(|relative| offset + relative)
            .context("macOS 命令行参数不完整")?;
        args.push(
            std::str::from_utf8(&bytes[offset..end])
                .context("macOS Host 命令行参数不是 UTF-8")?
                .to_owned(),
        );
        offset = end + 1;
    }
    Ok(args)
}

fn process_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        let result = unsafe { libc::kill(pid as i32, 0) };
        let access_denied = std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
        (result == 0 || access_denied) && !unix_process_is_zombie(pid)
    }
    #[cfg(windows)]
    {
        let handle = match open_windows_process(pid, PROCESS_QUERY_LIMITED_INFORMATION) {
            Ok(Some(handle)) => handle,
            Ok(None) => return false,
            // Access denied is not evidence of death. The subsequent identity/command
            // inspection reports the error and prevents stale-file deletion or signaling.
            Err(_) => return true,
        };
        let mut code = 0;
        let result = unsafe { GetExitCodeProcess(handle, &mut code) };
        unsafe {
            let _ = CloseHandle(handle);
        }
        if result.is_err() {
            return true;
        }
        code == STILL_ACTIVE.0 as u32
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

#[cfg(target_os = "linux")]
fn unix_process_is_zombie(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|state| {
            state
                .rsplit(')')
                .next()
                .map(|tail| tail.trim_start().starts_with('Z'))
        })
        .unwrap_or(false)
}

#[cfg(all(unix, not(target_os = "linux")))]
fn unix_process_is_zombie(_pid: u32) -> bool {
    false
}

fn terminate_record(record: &PidRecord) -> Result<()> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
        use windows::Win32::System::Threading::{
            TerminateProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        };
        let Some(handle) = open_windows_process(
            record.pid,
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE,
        )?
        else {
            return Ok(());
        };
        struct Handle(windows::Win32::Foundation::HANDLE);
        impl Drop for Handle {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
        let handle = Handle(handle);
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        unsafe { GetProcessTimes(handle.0, &mut created, &mut exited, &mut kernel, &mut user) }
            .context("终止前复核 Windows Host 创建时间失败")?;
        ensure!(
            filetime_to_ticks(created) == record.created_ticks,
            "PID {} 的创建身份已变化，拒绝终止",
            record.pid
        );
        let mut buffer = vec![0u16; 32768];
        let mut size = buffer.len() as u32;
        unsafe {
            QueryFullProcessImageNameW(
                handle.0,
                PROCESS_NAME_WIN32,
                windows::core::PWSTR(buffer.as_mut_ptr()),
                &mut size,
            )
        }
        .context("终止前复核 Windows Host 可执行文件失败")?;
        ensure!(
            same_path(
                &record.executable,
                Path::new(&String::from_utf16_lossy(&buffer[..size as usize])),
            ),
            "PID {} 的可执行文件已变化，拒绝终止",
            record.pid
        );
        unsafe { TerminateProcess(handle.0, 1) }.context("终止 Windows Host 失败")?;
        let waited = unsafe { WaitForSingleObject(handle.0, 3000) };
        ensure!(
            waited == WAIT_OBJECT_0 || waited == WAIT_TIMEOUT,
            "等待 Windows Host 退出失败"
        );
        if waited == WAIT_TIMEOUT {
            unsafe { TerminateProcess(handle.0, 1) }.context("强制终止 Windows Host 失败")?;
            let waited = unsafe { WaitForSingleObject(handle.0, 3000) };
            ensure!(
                waited == WAIT_OBJECT_0 || waited == WAIT_TIMEOUT,
                "强制终止后等待 Windows Host 退出失败"
            );
            ensure!(waited == WAIT_OBJECT_0, "Windows Host 未在超时前退出");
        }
        Ok(())
    }
    #[cfg(unix)]
    {
        send_unix_signal(record, libc::SIGTERM)?;
        for _ in 0..30 {
            if !process_identity_alive(record)? {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        send_unix_signal(record, libc::SIGKILL)?;
        for _ in 0..10 {
            if !process_identity_alive(record)? {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        bail!("Unix Host 未在强制终止后退出（PID {}）", record.pid);
    }
    #[cfg(not(any(unix, windows)))]
    {
        bail!("此平台不支持终止 Host")
    }
}

#[cfg(unix)]
fn send_unix_signal(record: &PidRecord, signal: i32) -> Result<()> {
    ensure!(
        process_identity_alive(record)?,
        "PID {} 已退出或身份变化",
        record.pid
    );
    #[cfg(target_os = "linux")]
    {
        #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
        {
            let fd = unsafe { libc::syscall(434, record.pid as libc::c_long, 0) } as i32; // pidfd_open
            if fd >= 0 {
                ensure!(
                    process_identity_alive(record)?,
                    "PID {} 在 pidfd 打开后身份变化",
                    record.pid
                );
                let result = unsafe {
                    libc::syscall(
                        424, // pidfd_send_signal
                        fd as libc::c_long,
                        signal as libc::c_long,
                        0 as libc::c_long,
                        0 as libc::c_long,
                    )
                };
                if result < 0 {
                    let error = std::io::Error::last_os_error();
                    unsafe {
                        let _ = libc::close(fd);
                    }
                    if error.raw_os_error() == Some(libc::ESRCH) {
                        return Ok(());
                    }
                    if !matches!(
                        error.raw_os_error(),
                        Some(libc::ENOSYS) | Some(libc::EINVAL)
                    ) {
                        return Err(error).context("pidfd_send_signal 失败");
                    }
                } else {
                    unsafe {
                        let _ = libc::close(fd);
                    }
                    return Ok(());
                }
            } else {
                let error = std::io::Error::last_os_error();
                if !matches!(
                    error.raw_os_error(),
                    Some(libc::ENOSYS) | Some(libc::EINVAL) | Some(libc::EPERM)
                ) {
                    return Err(error).context("pidfd_open 失败");
                }
            }
        }
        // Fallback for older kernels, seccomp, or unsupported Linux architectures.
        // /proc start ticks + boot ID are rechecked immediately before kill(2), but
        // unlike a pidfd this fallback still has an unavoidable check/signal TOCTOU.
        ensure!(
            process_identity_alive(record)?,
            "PID {} 在发送信号前身份变化",
            record.pid
        );
    }
    #[cfg(not(target_os = "linux"))]
    {
        // macOS has no portable pidfd; p_starttime is rechecked immediately before
        // kill(2), with the same unavoidable check/signal TOCTOU boundary.
        ensure!(
            process_identity_alive(record)?,
            "PID {} 在发送信号前身份变化",
            record.pid
        );
    }
    if unsafe { libc::kill(record.pid as i32, signal) } != 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            return Ok(());
        }
        return Err(error).context("发送 Unix Host 信号失败");
    }
    Ok(())
}

fn startup_registration(config: &Path) -> Result<Option<bool>> {
    if !startup_registered()? {
        return Ok(None);
    }
    #[cfg(windows)]
    {
        let output = Command::new("schtasks")
            .args(["/Query", "/TN", WINDOWS_TASK, "/XML"])
            .output()?;
        ensure!(output.status.success(), "读取 Windows 用户计划任务失败");
        let xml = decode_windows_output(&output.stdout)?;
        let arguments = windows_task_arguments(&xml)?;
        Ok(Some(arguments.is_some_and(|arguments| {
            split_windows_command_line(&arguments)
                .map(|args| windows_arguments_match_config(&args, config))
                .unwrap_or(false)
        })))
    }
    #[cfg(target_os = "linux")]
    {
        let unit = fs::read_to_string(unit_path()?)?;
        let expected = format!(
            "host run --config {}",
            systemd_quote(&config.to_string_lossy())?
        );
        Ok(Some(unit.contains(&expected)))
    }
    #[cfg(target_os = "macos")]
    {
        let plist = fs::read_to_string(plist_path()?)?;
        let expected = format!(
            "<string>{}</string>",
            xml_escape(&config.to_string_lossy())?
        );
        Ok(Some(plist.contains(&expected)))
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = config;
        Ok(None)
    }
}

#[cfg(windows)]
fn startup_register(exe: &Path, config: &Path) -> Result<()> {
    let restart = startup_registered()?;
    let xml = windows_task_xml(exe, config)?;
    let temp = config.with_file_name(format!(".dfy-host-task-{}.xml", std::process::id()));
    let result = (|| -> Result<()> {
        fs::write(
            &temp,
            xml.encode_utf16()
                .flat_map(|unit| unit.to_le_bytes())
                .collect::<Vec<_>>(),
        )?;
        let status = Command::new("schtasks")
            .args([
                "/Create",
                "/TN",
                WINDOWS_TASK,
                "/XML",
                temp.to_str().context("任务 XML 路径不是 UTF-8")?,
                "/F",
            ])
            .status()
            .context("schtasks 不存在")?;
        ensure!(status.success(), "创建 Windows 用户计划任务失败");
        if restart {
            startup_stop(config)?;
        }
        let status = Command::new("schtasks")
            .args(["/Run", "/TN", WINDOWS_TASK])
            .status()?;
        ensure!(status.success(), "启动 Windows 用户计划任务失败");
        Ok(())
    })();
    let _ = fs::remove_file(temp);
    result
}

#[cfg(windows)]
fn startup_stop(_config: &Path) -> Result<()> {
    // End is idempotent for an inactive task; schtasks reports that as failure.
    if !startup_registered()? {
        return Ok(());
    }
    let output = Command::new("schtasks")
        .args(["/End", "/TN", WINDOWS_TASK])
        .output()?;
    if !output.status.success() && !windows_task_end_is_inactive(&output) {
        bail!("停止 Windows 用户计划任务失败：{}", output.status);
    }
    Ok(())
}

#[cfg(windows)]
fn decode_windows_output(bytes: &[u8]) -> Result<String> {
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        ensure!(bytes.len() % 2 == 0, "schtasks 输出不是完整 UTF-16");
        let little_endian = bytes.starts_with(&[0xff, 0xfe]);
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|pair| {
                if little_endian {
                    u16::from_le_bytes([pair[0], pair[1]])
                } else {
                    u16::from_be_bytes([pair[0], pair[1]])
                }
            })
            .collect();
        return Ok(String::from_utf16_lossy(&units).to_string());
    }
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

#[cfg(windows)]
fn windows_task_end_is_inactive(output: &std::process::Output) -> bool {
    let text = decode_windows_output(&output.stdout).unwrap_or_default()
        + &decode_windows_output(&output.stderr).unwrap_or_default();
    windows_task_end_text_is_inactive(&text)
}

#[cfg(windows)]
fn windows_task_end_text_is_inactive(text: &str) -> bool {
    let text = text.to_lowercase();
    [
        "not running",
        "is not currently running",
        "not active",
        "没有运行",
        "未运行",
    ]
    .iter()
    .any(|message| text.contains(message))
}

#[cfg(windows)]
fn startup_unregister() -> Result<()> {
    if !startup_registered()? {
        return Ok(());
    }
    let output = Command::new("schtasks")
        .args(["/Delete", "/TN", WINDOWS_TASK, "/F"])
        .output()?;
    ensure!(output.status.success(), "删除 Windows 用户计划任务失败");
    Ok(())
}

#[cfg(windows)]
fn startup_registered() -> Result<bool> {
    Ok(Command::new("schtasks")
        .args(["/Query", "/TN", WINDOWS_TASK])
        .output()?
        .status
        .success())
}

#[cfg(target_os = "linux")]
fn unit_path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("缺少 HOME，无法定位用户 systemd")?;
    Ok(PathBuf::from(home).join(".config/systemd/user/dfy-host.service"))
}

#[cfg(target_os = "linux")]
fn startup_register(exe: &Path, config: &Path) -> Result<()> {
    let path = unit_path()?;
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&path, systemd_unit(exe, config)?)?;
    for args in [
        vec!["--user", "daemon-reload"],
        vec!["--user", "enable", SYSTEMD_UNIT],
        vec!["--user", "restart", SYSTEMD_UNIT],
    ] {
        let status = Command::new("systemctl")
            .args(args)
            .status()
            .context("systemctl 不存在；需要用户 systemd 会话")?;
        ensure!(status.success(), "用户 systemd 注册失败");
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn startup_stop(_config: &Path) -> Result<()> {
    if !startup_registered()? {
        return Ok(());
    }
    let output = Command::new("systemctl")
        .args(["--user", "stop", SYSTEMD_UNIT])
        .output()?;
    ensure!(output.status.success(), "停止用户 systemd Host 失败");
    Ok(())
}

#[cfg(target_os = "linux")]
fn startup_unregister() -> Result<()> {
    for args in [
        vec!["--user", "disable", SYSTEMD_UNIT],
        vec!["--user", "daemon-reload"],
    ] {
        let status = Command::new("systemctl")
            .args(args)
            .status()
            .context("systemctl 不存在；无法验证用户服务禁用状态")?;
        ensure!(status.success(), "用户 systemd 禁用或 daemon-reload 失败");
    }
    fs::remove_file(unit_path()?).context("删除用户 systemd unit 失败")?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn startup_registered() -> Result<bool> {
    Ok(Command::new("systemctl")
        .args(["--user", "is-enabled", SYSTEMD_UNIT])
        .output()?
        .status
        .success())
}

#[cfg(target_os = "macos")]
fn plist_path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("缺少 HOME，无法定位 LaunchAgent")?;
    Ok(PathBuf::from(home).join("Library/LaunchAgents/remote.dafeiyu.host.plist"))
}

#[cfg(target_os = "macos")]
fn startup_register(exe: &Path, config: &Path) -> Result<()> {
    let path = plist_path()?;
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&path, launch_agent_plist(exe, config)?)?;
    if startup_registered()? {
        startup_stop(config)?;
    }
    let domain = format!("gui/{}", unsafe { libc::getuid() });
    launchctl_checked(
        &[
            "bootstrap",
            &domain,
            path.to_str().context("LaunchAgent 路径不是 UTF-8")?,
        ],
        false,
    )?;
    launchctl_checked(&["enable", &format!("{domain}/{SERVICE}")], false)?;
    ensure!(startup_registered()?, "LaunchAgent 加载后仍不可查询");
    Ok(())
}

#[cfg(target_os = "macos")]
fn startup_stop(_config: &Path) -> Result<()> {
    if !startup_registered()? {
        return Ok(());
    }
    let target = format!("gui/{}/{SERVICE}", unsafe { libc::getuid() });
    launchctl_checked(&["bootout", &target], true)?;
    ensure!(
        !startup_registered()?,
        "LaunchAgent bootout 后仍处于加载状态"
    );
    Ok(())
}

#[cfg(target_os = "macos")]
fn startup_unregister() -> Result<()> {
    let target = format!("gui/{}/{SERVICE}", unsafe { libc::getuid() });
    // A successful disable is required even when the service is already unloaded.
    launchctl_checked(&["disable", &target], false)?;
    launchctl_checked(&["bootout", &target], true)?;
    ensure!(
        !startup_registered()?,
        "删除 LaunchAgent 前服务仍处于加载状态"
    );
    fs::remove_file(plist_path()?).context("删除 LaunchAgent 失败")?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn launchctl_checked(args: &[&str], allow_not_loaded: bool) -> Result<()> {
    let output = Command::new("launchctl")
        .args(args)
        .output()
        .context("launchctl 不存在")?;
    ensure!(
        output.status.success() || (allow_not_loaded && launchd_output_is_not_loaded(&output)),
        "launchctl {} 失败：{}",
        args.first().unwrap_or(&""),
        output.status
    );
    Ok(())
}

#[cfg(target_os = "macos")]
fn launchd_output_is_not_loaded(output: &std::process::Output) -> bool {
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let text = text.to_lowercase();
    [
        "not loaded",
        "could not find service",
        "could not find specified service",
        "no such process",
    ]
    .iter()
    .any(|message| text.contains(message))
}

#[cfg(target_os = "macos")]
fn startup_registered() -> Result<bool> {
    Ok(launch_agent_loaded(unsafe { libc::getuid() }))
}

/// plist 是否真的被 launchd 加载。找不到 launchctl（受限环境、容器里）时按"已注册"
/// 处理——用户可能在任何时刻登录，把状态判成里外两种都会误导。
#[cfg(target_os = "macos")]
fn launch_agent_loaded(uid: u32) -> bool {
    match Command::new("launchctl")
        .args(["print", &format!("gui/{uid}/{SERVICE}")])
        .output()
    {
        Ok(output) => {
            output.status.success() || !launchd_output_is_not_loaded(&output)
        }
        Err(_) => true,
    }
}

/// Run the host through the *app bundle* so macOS attributes the TCC checks to
/// `remote.dafeiyu.app` instead of the nested `dfy` helper (UU Remote does the same
/// with `UURemoteService`). SSH and launchd both start processes outside the GUI
/// session, and the Accessibility check there resolves to the helper's own code
/// identity, which the app's grant never matches.
#[cfg(target_os = "macos")]
fn restart_via_bundle(exe: &Path) -> Result<bool> {
    let Some(main) = bundle_main_executable(exe) else {
        return Ok(false);
    };
    let mut command = Command::new(&main);
    command.arg("--permissions");
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
        .spawn()
        .with_context(|| format!("启动 {} 失败", main.display()))?;
    Ok(true)
}

#[cfg(not(target_os = "macos"))]
fn restart_via_bundle(_exe: &Path) -> Result<bool> {
    Ok(false)
}

fn launch_self_when_ready(exe: &Path) -> Result<()> {
    restart_via_bundle(exe)?;
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn startup_register(_: &Path, _: &Path) -> Result<()> {
    bail!("此平台不支持登录自启动")
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn startup_stop(_: &Path) -> Result<()> {
    Ok(())
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn startup_unregister() -> Result<()> {
    Ok(())
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn startup_registered() -> Result<bool> {
    Ok(false)
}

/// Extract the first Task Scheduler Arguments element. Real schtasks /XML output
/// keeps quote characters literal in element text; only XML entities are decoded.
#[cfg(any(windows, test))]
fn windows_task_arguments(xml: &str) -> Result<Option<String>> {
    let Some(start) = xml.find("<Arguments") else {
        return Ok(None);
    };
    ensure!(
        xml[start + "<Arguments".len()..]
            .chars()
            .next()
            .is_some_and(|value| value.is_whitespace() || value == '>'),
        "Windows 任务 XML 的 Arguments 元素名称非法"
    );
    let open_end = xml[start..]
        .find('>')
        .map(|offset| start + offset + 1)
        .context("Windows 任务 XML 缺少 Arguments 起始标签结尾")?;
    let content_start = open_end;
    let content_end = xml[content_start..]
        .find("</Arguments>")
        .map(|offset| content_start + offset)
        .context("Windows 任务 XML 缺少 Arguments 结束标签")?;
    let raw = &xml[content_start..content_end];
    ensure!(
        !raw.contains('<'),
        "Windows 任务 Arguments 包含未转义的子元素"
    );
    decode_xml_entities(raw).map(Some)
}

#[cfg(any(windows, test))]
fn decode_xml_entities(text: &str) -> Result<String> {
    let mut decoded = String::new();
    let mut rest = text;
    while let Some(index) = rest.find('&') {
        decoded.push_str(&rest[..index]);
        let entity = &rest[index + 1..];
        let end = entity.find(';').context("Windows 任务 XML 实体缺少分号")?;
        let name = &entity[..end];
        let value = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            numeric if numeric.starts_with("#x") || numeric.starts_with("#X") => {
                let radix_text = &numeric[2..];
                ensure!(!radix_text.is_empty(), "Windows 任务 XML 数字实体为空");
                let value = u32::from_str_radix(radix_text, 16)
                    .context("Windows 任务 XML 十六进制实体非法")?;
                char::from_u32(value).context("Windows 任务 XML 实体不是有效 Unicode")?
            }
            numeric if numeric.starts_with('#') => {
                let value = numeric[1..]
                    .parse::<u32>()
                    .context("Windows 任务 XML 十进制实体非法")?;
                char::from_u32(value).context("Windows 任务 XML 实体不是有效 Unicode")?
            }
            _ => bail!("Windows 任务 XML 实体不受支持：{name}"),
        };
        decoded.push(value);
        rest = &entity[end + 1..];
    }
    decoded.push_str(rest);
    Ok(decoded)
}

fn xml_escape(text: &str) -> Result<String> {
    ensure!(
        !text.chars().any(|c| c.is_control()),
        "XML 路径不能包含控制字符"
    );
    Ok(text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;"))
}

#[cfg(any(windows, test))]
fn windows_task_xml(exe: &Path, config: &Path) -> Result<String> {
    let exe_text = exe.to_string_lossy();
    let cwd = exe_text
        .rsplit_once('\\')
        .map(|(parent, _)| parent)
        .filter(|value| !value.is_empty())
        .context("可执行文件路径缺少父目录")?;
    let exe = xml_escape(&exe_text)?;
    let config = xml_escape(&config.to_string_lossy())?;
    let user = std::env::var("USERNAME").unwrap_or_default();
    let user = xml_escape(&user)?;
    let working_directory = xml_escape(cwd)?;
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Dafeiyu Remote Host (current user, after login)</Description></RegistrationInfo>
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><RestartOnFailure><Interval>PT1M</Interval><Count>3</Count></RestartOnFailure><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><AllowHardTerminate>true</AllowHardTerminate><StartWhenAvailable>true</StartWhenAvailable><RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable><IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd><RestartOnIdle>false</RestartOnIdle></IdleSettings><AllowStartOnDemand>true</AllowStartOnDemand><Enabled>true</Enabled><Hidden>false</Hidden><RunOnlyIfIdle>false</RunOnlyIfIdle><WakeToRun>false</WakeToRun><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>7</Priority></Settings>
  <Actions Context="Author"><Exec><Command>"{exe}"</Command><Arguments>host run --config "{config}"</Arguments><WorkingDirectory>{working_directory}</WorkingDirectory></Exec></Actions>
</Task>"#
    ))
}

/// Systemd quoting is argument-level (not shell); `%` is escaped as a specifier.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn systemd_unit(exe: &Path, config: &Path) -> Result<String> {
    let exe = systemd_quote(&exe.to_string_lossy())?;
    let config = systemd_quote(&config.to_string_lossy())?;
    Ok(format!("[Unit]\nDescription=Dafeiyu Remote Host (current user)\nAfter=default.target\n\n[Service]\nType=simple\nExecStart={exe} host run --config {config}\nRestart=on-failure\nRestartSec=3\n\n[Install]\nWantedBy=default.target\n"))
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn systemd_quote(text: &str) -> Result<String> {
    ensure!(
        !text.chars().any(|c| c.is_control()),
        "systemd 路径不能包含控制字符"
    );
    Ok(format!(
        "\"{}\"",
        text.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('%', "%%")
            .replace('$', "$$")
    ))
}

/// 可执行文件若位于某个 `.app` 包内，读取该应用包的 `CFBundleIdentifier`。
///
/// macOS 的 TCC 权限按「代码归属的应用」记录：从 `.app` 包内启动的进程会被归到
/// 应用包（用户只需在系统设置里给应用授权一次），而散放在 `/usr/local/bin` 的
/// 可执行文件则没有这层归属。开机自启的 LaunchAgent 需要与图形界面进程使用同一
/// 身份，所以在写 plist 时把外层应用包的 bundle id 一并告诉 launchd
/// （`AssociatedBundleIdentifiers`，与 UU 远程等远控软件的做法一致）。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn app_bundle_for_exe(exe: &Path) -> Option<PathBuf> {
    let mut current = exe.parent();
    while let Some(dir) = current {
        if dir.extension().is_some_and(|ext| ext == "app") {
            return Some(dir.to_path_buf());
        }
        current = dir.parent();
    }
    None
}

fn bundle_info_value(bundle: &Path, key: &str) -> Option<String> {
    let info = bundle.join("Contents/Info.plist");
    let text = fs::read_to_string(&info).ok()?;
    let rest = text.split(&format!("<key>{key}</key>")).nth(1)?;
    let value = rest.split("<string>").nth(1)?;
    Some(value.split("</string>").next()?.trim().to_owned())
}

fn bundle_identifier_for_exe(exe: &Path) -> Option<String> {
    bundle_info_value(&app_bundle_for_exe(exe)?, "CFBundleIdentifier")
}

/// UU Remote–style login item: run the *bundle's own* main executable in headless
/// host mode instead of the nested `dfy` helper. macOS attributes Accessibility to
/// the code identity of the program launchd starts, so only the app itself (or a
/// child it spawns) inherits the grant the user made for the app bundle.
fn bundle_main_executable(exe: &Path) -> Option<PathBuf> {
    let bundle = app_bundle_for_exe(exe)?;
    let name = bundle_info_value(&bundle, "CFBundleExecutable")?;
    Some(bundle.join("Contents/MacOS").join(name))
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn launch_agent_plist(exe: &Path, config: &Path) -> Result<String> {
    let bundle = bundle_identifier_for_exe(exe);
    // UU Remote 的做法：登录项跑应用包内的主可执行文件（--host-only 无界面模式），
    // 由它再 spawn `dfy agent`；这样子进程继承应用包的 TCC 身份（辅助功能授权才生效）。
    // 只有当 exe 不在应用包里（开发构建/其他安装方式）时才退回 `dfy host run`。
    let (program, arguments) = match bundle_main_executable(exe) {
        Some(main) => (
            main,
            vec![
                "--host-only".to_owned(),
                config.to_string_lossy().into_owned(),
            ],
        ),
        None => (
            exe.to_path_buf(),
            vec![
                "host".to_owned(),
                "run".to_owned(),
                "--config".to_owned(),
                config.to_string_lossy().into_owned(),
            ],
        ),
    };
    let program = xml_escape(&program.to_string_lossy())?;
    let mut arguments_xml = String::new();
    for argument in &arguments {
        arguments_xml.push_str(&format!("<string>{}</string>", xml_escape(argument)?));
    }
    let bundle_block = match &bundle {
        Some(identifier) => format!(
            "<key>AssociatedBundleIdentifiers</key><array><string>{}</string></array>\n",
            xml_escape(identifier)?
        ),
        None => String::new(),
    };
    // 登录项没有终端可看输出：把被控端的日志落到固定文件，便于用户和我们排查
    // 「授权后为什么还是不能控制」这类问题（UU 也把服务日志写进 ~/Library/Logs）。
    let log_block = match std::env::var_os("HOME") {
        Some(home) => {
            let log = PathBuf::from(home).join("Library/Logs/remote.dafeiyu.host.log");
            let log = xml_escape(&log.to_string_lossy())?;
            format!(
                "<key>StandardOutPath</key><string>{log}</string>\n<key>StandardErrorPath</key><string>{log}</string>\n"
            )
        }
        None => String::new(),
    };
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>{SERVICE}</string>
<key>ProgramArguments</key><array><string>{program}</string>{arguments_xml}</array>
{bundle_block}{log_block}<key>LimitLoadToSessionType</key><array><string>LoginWindow</string><string>Aqua</string></array>
<key>ProcessType</key><string>Interactive</string>
<key>ThrottleInterval</key><integer>5</integer>
<key>RunAtLoad</key><true/>
<key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
</dict></plist>
"#
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn systemd_escapes_shell_metacharacters_spaces_and_specifiers() {
        let exe = Path::new("/tmp/a & $(touch nope)/dfy");
        let config = Path::new("/tmp/100% \"quoted\"/host.toml");
        let unit = systemd_unit(exe, config).unwrap();
        assert!(unit.contains("Restart=on-failure\nRestartSec=3"));
        assert!(unit.contains("$$(touch nope)/dfy"));
        assert!(unit.contains("100%% \\\"quoted\\\""));
        assert!(!unit.contains("\n/"));
        assert!(systemd_unit(Path::new("/tmp/bad\npath"), config).is_err());
    }

    #[test]
    fn plist_escapes_xml_and_keeps_each_argument_separate() {
        let plist = launch_agent_plist(
            Path::new("/tmp/A & B/dfy"),
            Path::new("/tmp/<config> \"x\".toml"),
        )
        .unwrap();
        assert!(plist.contains("A &amp; B/dfy"));
        assert!(plist.contains("&lt;config&gt; &quot;x&quot;.toml"));
        assert!(plist.contains("<key>SuccessfulExit</key><false/>"));
        assert!(launch_agent_plist(Path::new("/tmp/bad\npath"), Path::new("host.toml")).is_err());
    }

    #[test]
    fn windows_xml_escapes_paths_and_uses_login_restart_and_ignore_new() {
        let xml = windows_task_xml(
            Path::new(r"C:\A & B\dfy.exe"),
            Path::new(r"C:\x<y>\host.toml"),
        )
        .unwrap();
        assert!(xml.contains("C:\\A &amp; B\\dfy.exe"));
        assert!(xml.contains("C:\\x&lt;y&gt;\\host.toml"));
        assert!(xml.contains("<LogonTrigger>"));
        assert!(xml.contains("<LogonType>InteractiveToken</LogonType>"));
        assert!(xml.contains("<RunLevel>LeastPrivilege</RunLevel>"));
        assert!(xml.contains("<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>"));
        assert!(xml.contains("<RestartOnFailure>"));
        assert!(xml.contains("<UserId>"));
        assert!(windows_task_xml(Path::new("bad\npath"), Path::new("host.toml")).is_err());
    }

    #[test]
    fn xml_escapes_quotes_and_ampersands() {
        assert_eq!(xml_escape("a&<>\"'").unwrap(), "a&amp;&lt;&gt;&quot;&apos;");
    }

    #[test]
    fn scheduler_xml_decodes_literal_quotes_and_ampersands() {
        let xml = r#"<Task><Actions><Exec><Arguments>host run --config "C:\A &amp; B\host.toml"</Arguments></Exec></Actions></Task>"#;
        let arguments = windows_task_arguments(xml).unwrap().unwrap();
        assert_eq!(arguments, r#"host run --config "C:\A & B\host.toml""#);
        let args = split_windows_command_line(&arguments).unwrap();
        assert!(windows_arguments_match_config(
            &args,
            Path::new(r"C:\A & B\host.toml")
        ));
        assert!(!windows_arguments_match_config(
            &args,
            Path::new(r"C:\A & B\host.json")
        ));
        assert!(windows_task_arguments("<Task/>").unwrap().is_none());
        assert!(windows_task_arguments("<Arguments>x&bogus;y</Arguments>").is_err());
    }

    #[test]
    fn windows_command_line_parser_preserves_quoted_paths_and_backslashes() {
        let args = split_windows_command_line(
            r#""C:\Program Files\dfy.exe" host run --config "C:\A & B\host.toml""#,
        )
        .unwrap();
        assert_eq!(args[0], r"C:\Program Files\dfy.exe");
        assert!(windows_arguments_match_config(
            &args,
            Path::new(r"C:\A & B\host.toml")
        ));
        let quoted = split_windows_command_line(r#"host run --config "C:\quoted\"name" "#).unwrap();
        assert_eq!(quoted.last().unwrap(), r#"C:\quoted"name"#);
        assert!(split_windows_command_line(r##"host run --config "C:\broken"##).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn windows_command_line_parser_preserves_verbatim_paths() {
        let args = split_windows_command_line(
            r#""\\?\D:\agent working\dafeiyu\target\debug\dfy.exe" host run --config "\\?\D:\agent working\dafeiyu\.tmp\host.toml""#,
        )
        .unwrap();
        assert!(windows_arguments_match_config(
            &args,
            Path::new(r"D:\agent working\dafeiyu\.tmp\host.toml")
        ));
    }

    #[cfg(windows)]
    #[test]
    fn full_filetime_identity_is_not_truncated_to_milliseconds() {
        let created = FILETIME {
            dwLowDateTime: 0x1234_5678,
            dwHighDateTime: 0x01D9_ABCD,
        };
        let ticks = filetime_to_ticks(created);
        assert_eq!(ticks, 0x01D9_ABCD_1234_5678);
        assert_ne!(ticks, ticks / 10_000);
        assert_eq!(ticks % 10_000, 5_560);
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_and_drive_paths_compare_equivalently() {
        assert!(same_path(
            r"\\?\C:\Users\Test\host.toml",
            Path::new(r"c:\users\test\HOST.toml")
        ));
        assert!(same_path(
            r"\\?\UNC\Server\Share\host.toml",
            Path::new(r"\\server\share\host.toml")
        ));
        assert!(!same_path(
            r"\\?\C:\Users\Test\host.toml",
            Path::new(r"C:\Users\Test\host.json")
        ));
    }

    #[cfg(windows)]
    #[test]
    fn inactive_task_end_messages_are_idempotent_but_other_errors_are_not() {
        assert!(windows_task_end_text_is_inactive(
            "ERROR: The task is not running."
        ));
        assert!(windows_task_end_text_is_inactive("错误：任务没有运行。"));
        assert!(!windows_task_end_text_is_inactive(
            "ERROR: Access is denied."
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn proc_start_ticks_parse_field_22_after_parenthesized_comm() {
        let mut fields = vec!["S"; 20];
        fields[19] = "123456789";
        let stat = format!("42 (name with ) paren) {}", fields.join(" "));
        assert_eq!(parse_proc_start_ticks(&stat).unwrap(), 123456789);
        assert!(parse_proc_start_ticks("42 (short) S 1").is_err());
    }

    fn test_config_dir(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "dfy-host-lifecycle-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn runtime_names_include_the_complete_filename() {
        let toml = Path::new("/tmp/host.toml");
        let json = Path::new("/tmp/host.json");
        assert_eq!(runtime_stem(toml), "host.toml");
        assert_ne!(log_path(toml), log_path(json));
        assert_ne!(pid_path(toml), pid_path(json));
    }

    #[test]
    fn pid_lease_is_exclusive_and_releases_only_its_own_record() {
        let dir = test_config_dir("lease");
        fs::create_dir_all(&dir).unwrap();
        let config = dir.join("host.toml");
        let lease = acquire_pid_lease(&config).unwrap();
        let own = fs::read(pid_path(&config)).unwrap();
        assert_eq!(parse_pid_record(&own).unwrap().pid, std::process::id());
        fs::write(pid_path(&config), b"foreign-record").unwrap();
        drop(lease);
        assert_eq!(fs::read(pid_path(&config)).unwrap(), b"foreign-record");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_and_live_foreign_pid_records_are_never_overwritten() {
        let dir = test_config_dir("foreign");
        fs::create_dir_all(&dir).unwrap();
        let config = dir.join("host.toml");
        fs::write(pid_path(&config), b"{corrupt").unwrap();
        assert!(acquire_pid_lease(&config).is_err());
        assert_eq!(fs::read(pid_path(&config)).unwrap(), b"{corrupt");

        let mut foreign = own_pid_record(&config).unwrap();
        foreign.pid = std::process::id();
        let bytes = foreign.bytes().unwrap();
        fs::write(pid_path(&config), &bytes).unwrap();
        // The test process is live but its command line is not `host run`.
        assert!(acquire_pid_lease(&config).is_err());
        assert_eq!(fs::read(pid_path(&config)).unwrap(), bytes);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn dead_pid_record_is_cleaned_before_create_new_lease() {
        let dir = test_config_dir("stale");
        fs::create_dir_all(&dir).unwrap();
        let config = dir.join("host.toml");
        let mut stale = own_pid_record(&config).unwrap();
        stale.pid = i32::MAX as u32;
        fs::write(pid_path(&config), stale.bytes().unwrap()).unwrap();
        let lease = acquire_pid_lease(&config).unwrap();
        assert_eq!(read_pid(&config).unwrap().unwrap().pid, std::process::id());
        drop(lease);
        assert!(read_pid(&config).unwrap().is_none());
        let _ = fs::remove_dir_all(dir);
    }
}
