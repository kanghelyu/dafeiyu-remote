// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// Copyright (c) 2026 Dafeiyu Remote contributors

//! 被控端权限自检：画面采集（屏幕录制）与键鼠控制（辅助功能）。
//!
//! macOS 的系统权限（TCC）按「哪个进程申请」记录，被控端以什么方式启动会直接影响
//! 能否拿到权限：从终端/应用窗口启动时归属外层应用，由 launchd 直接启动的后台进程
//! 则归属它自己的可执行文件。这里把状态暴露给命令行与管理器，便于像其它远程软件那样
//! 在界面上提示「去开启」并在授权后提示重启被控端。

use anyhow::Result;

/// 一项系统权限的状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionStatus {
    /// 已授权，可直接使用。
    Granted,
    /// 未授权，需要用户到系统设置里开启。
    Missing,
    /// 当前平台不需要这项权限。
    NotRequired,
}

impl PermissionStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Missing => "missing",
            Self::NotRequired => "not-required",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Granted => "已授权",
            Self::Missing => "未授权",
            Self::NotRequired => "无需授权",
        }
    }

    fn from_check(value: Option<bool>) -> Self {
        match value {
            Some(true) => Self::Granted,
            Some(false) => Self::Missing,
            None => Self::NotRequired,
        }
    }
}

/// 平台权限总览。
#[derive(Debug, Clone, Copy)]
pub struct PermissionReport {
    /// 画面采集（macOS 对应「屏幕录制与系统录音」）。
    pub screen_capture: PermissionStatus,
    /// 键鼠控制注入（macOS 对应「辅助功能」）。
    pub input_injection: PermissionStatus,
}

impl PermissionReport {
    /// 是否有任何一项缺失（`NotRequired` 视为满足）。
    pub fn all_granted(&self) -> bool {
        self.screen_capture != PermissionStatus::Missing
            && self.input_injection != PermissionStatus::Missing
    }
}

/// macOS 系统设置中的隐私面板。
#[derive(Debug, Clone, Copy)]
pub enum PrivacyPane {
    /// 屏幕录制。
    ScreenCapture,
    /// 辅助功能。
    Accessibility,
}

impl PrivacyPane {
    /// 系统设置深链接。
    pub fn url(self) -> &'static str {
        match self {
            Self::ScreenCapture => {
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_ScreenCapture"
            }
            Self::Accessibility => {
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility"
            }
        }
    }
}

/// 查询当前进程被系统认可的权限状态。
pub fn report() -> PermissionReport {
    PermissionReport {
        screen_capture: PermissionStatus::from_check(
            dfy_input::permissions::screen_capture_trusted(),
        ),
        input_injection: PermissionStatus::from_check(
            dfy_input::permissions::accessibility_trusted(),
        ),
    }
}

/// 主动触发系统授权提示（仅 macOS 有效）。
///
/// - 屏幕录制：调用 `CGRequestScreenCaptureAccess`，系统会弹出授权对话框；
/// - 辅助功能：调用 `AXIsProcessTrustedWithOptions(kAXTrustedCheckOptionPrompt)`，
///   系统会弹出「是否允许控制这台电脑」对话框；用户拒绝时再打开
///   「系统设置 → 隐私与安全性 → 辅助功能」由用户手动勾选。
///
/// 返回触发后立即复查到的状态（刚授权时系统往往要求重启进程后才生效）。
pub fn request() -> PermissionReport {
    dfy_input::permissions::request_screen_capture();
    let trusted = dfy_input::permissions::request_accessibility();
    if trusted == Some(false) {
        let _ = open_privacy_pane(PrivacyPane::Accessibility);
    }
    report()
}

/// 用系统默认方式打开隐私面板（非 macOS 无操作）。
pub fn open_privacy_pane(pane: PrivacyPane) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(pane.url())
            .status()
            .map(|_| ())
            .map_err(|error| anyhow::anyhow!("打开系统设置失败：{error}"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = pane;
        Ok(())
    }
}

/// 命令行入口：`dfy permissions [--json] [--request]`。
pub fn run(json: bool, request_prompt: bool) -> Result<()> {
    let report = if request_prompt { request() } else { report() };
    if json {
        println!(
            "{{\"platform\":\"{}\",\"screen_capture\":\"{}\",\"input_injection\":\"{}\",\"all_granted\":{}}}",
            std::env::consts::OS,
            report.screen_capture.as_str(),
            report.input_injection.as_str(),
            report.all_granted()
        );
        return Ok(());
    }

    println!("Dafeiyu Remote 权限检查（{}）", std::env::consts::OS);
    println!("  画面采集（屏幕录制）：{}", report.screen_capture.label());
    println!("  键鼠控制（辅助功能）：{}", report.input_injection.label());
    println!();
    if report.all_granted() {
        println!("权限齐全，可以直接开始被控。");
        return Ok(());
    }
    println!("需要授权时请按以下步骤操作：");
    if report.screen_capture == PermissionStatus::Missing {
        println!("  1. 打开「录屏与系统录音」，勾选 Dafeiyu Remote 并重启被控端；");
        println!("     {}", PrivacyPane::ScreenCapture.url());
    }
    if report.input_injection == PermissionStatus::Missing {
        println!("  2. 打开「辅助功能」，勾选 Dafeiyu Remote 并重启被控端；");
        println!("     {}", PrivacyPane::Accessibility.url());
    }
    println!("提示：授权后必须退出并重新启动被控端（或重新打开应用）才会生效。");
    Ok(())
}

/// 打开「系统设置 → 隐私与安全性 → 屏幕录制 / 辅助功能」面板。
/// 被控端在图形界面里点「去开启权限」时调用：只打开面板，不触发任何授权弹窗。
pub fn open_panel() -> Result<()> {
    open_privacy_pane(PrivacyPane::ScreenCapture)?;
    open_privacy_pane(PrivacyPane::Accessibility)?;
    println!(
        "已打开「系统设置 → 隐私与安全性」：请分别允许“屏幕录制”与“辅助功能”，然后重新启动被控端"
    );
    Ok(())
}
