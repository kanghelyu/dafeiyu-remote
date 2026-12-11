// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// Copyright (c) 2026 Dafeiyu Remote contributors

//! 平台权限查询（桌面被控端所需）。
//!
//! macOS 的 TCC 权限按「申请进程的代码身份」记录：同一个 `dfy` 可执行文件，
//! 从终端或应用窗口启动时归属于外层应用，由 launchd 直接启动的后台任务则归属
//! 它自己。因此这里只提供「当前进程」的真实状态，由命令行/管理器负责提示用户
//! 到系统设置里授权，并在授权后重启被控端。
//!
//! 返回 `None` 表示当前平台不需要这项系统授权（Windows/Linux 均如此）。

/// 当前进程是否被系统允许注入键鼠事件；`None` 表示该平台不需要授权。
#[cfg(target_os = "macos")]
pub fn accessibility_trusted() -> Option<bool> {
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }
    // SAFETY: AXIsProcessTrusted 不接受参数，只查询当前进程的辅助功能授权状态。
    Some(unsafe { AXIsProcessTrusted() })
}

/// 非 macOS：被控端注入键鼠不需要系统级授权。
#[cfg(not(target_os = "macos"))]
pub fn accessibility_trusted() -> Option<bool> {
    None
}

/// 当前进程是否已被允许采集屏幕内容；`None` 表示该平台不需要授权。
#[cfg(target_os = "macos")]
pub fn screen_capture_trusted() -> Option<bool> {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
    }
    // SAFETY: CGPreflightScreenCaptureAccess 不接受参数，只查询屏幕录制授权状态。
    Some(unsafe { CGPreflightScreenCaptureAccess() })
}

/// 非 macOS：采集屏幕不需要系统级授权。
#[cfg(not(target_os = "macos"))]
pub fn screen_capture_trusted() -> Option<bool> {
    None
}

/// 触发系统的辅助功能授权对话框（仅 macOS）。
///
/// 使用 `AXIsProcessTrustedWithOptions` 并传入 `kAXTrustedCheckOptionPrompt=true`：
/// 系统会弹出「XXX 想要控制这台电脑」的对话框，用户点「打开系统设置」后到
/// 「辅助功能」里勾选即可（与 UU 远程/其它远控软件的首次启动流程一致）。
/// 返回当前进程的授权状态；非 macOS 返回 `None`。
#[cfg(target_os = "macos")]
pub fn request_accessibility() -> Option<bool> {
    use std::ffi::c_void;
    type CFTypeRef = *const c_void;
    type CFBooleanRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFDictionaryRef = *const c_void;
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        static kAXTrustedCheckOptionPrompt: CFStringRef;
        fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> bool;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFBooleanTrue: CFBooleanRef;
        fn CFDictionaryCreate(
            allocator: CFTypeRef,
            keys: *const CFTypeRef,
            values: *const CFTypeRef,
            num_values: isize,
            key_callbacks: CFTypeRef,
            value_callbacks: CFTypeRef,
        ) -> CFDictionaryRef;
        fn CFRelease(cf: CFTypeRef);
    }
    // SAFETY: 只创建一个小字典并释放；AXIsProcessTrustedWithOptions 读取该字典查询/触发授权。
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt as CFTypeRef];
        let values = [kCFBooleanTrue as CFTypeRef];
        let dict = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            std::ptr::null(),
            std::ptr::null(),
        );
        if dict.is_null() {
            return Some(false);
        }
        let trusted = AXIsProcessTrustedWithOptions(dict);
        CFRelease(dict as CFTypeRef);
        Some(trusted)
    }
}

/// 非 macOS：无操作。
#[cfg(not(target_os = "macos"))]
pub fn request_accessibility() -> Option<bool> {
    None
}

/// 触发系统的屏幕录制授权对话框（仅 macOS；首次调用时弹出，之后由系统设置决定）。
#[cfg(target_os = "macos")]
pub fn request_screen_capture() {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGRequestScreenCaptureAccess() -> bool;
    }
    // SAFETY: CGRequestScreenCaptureAccess 不接受参数；返回值表示是否已授权，这里忽略。
    let _ = unsafe { CGRequestScreenCaptureAccess() };
}

/// 非 macOS：无操作。
#[cfg(not(target_os = "macos"))]
pub fn request_screen_capture() {}
