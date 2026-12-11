// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
//! Current-user secret storage. Never writes plaintext to a profile or command line.

#[cfg(any(
    windows,
    target_os = "linux",
    not(any(windows, target_os = "macos", target_os = "linux"))
))]
use anyhow::bail;
#[cfg(any(windows, target_os = "linux"))]
use anyhow::Context;
use anyhow::{ensure, Result};
use sha2::{Digest, Sha256};
#[cfg(target_os = "linux")]
use std::io::Write;
use zeroize::Zeroizing;

const MAX_ACCOUNT_BYTES: usize = 256;
const MAX_SECRET_BYTES: usize = 64 * 1024;

/// Protect bytes for this OS user. The returned string is safe to persist in TOML.
pub fn protect(service: &str, account: &str, plaintext: &[u8]) -> Result<String> {
    validate(service, account, plaintext.len())?;
    #[cfg(windows)]
    {
        win_dpapi::protect(service, account, plaintext)
    }
    #[cfg(target_os = "macos")]
    {
        macos::protect(service, account, plaintext)
    }
    #[cfg(target_os = "linux")]
    {
        linux::protect(service, account, plaintext)
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (service, account, plaintext);
        bail!("此平台不支持桌面凭据存储")
    }
}

/// Remove a secure-store entry after an unsuccessful first-time profile commit.
/// DPAPI needs no deletion because its ciphertext lives in the profile itself.
pub fn remove(service: &str, account: &str) -> Result<()> {
    validate(service, account, 0)?;
    #[cfg(windows)]
    {
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        macos::remove(service, account)
    }
    #[cfg(target_os = "linux")]
    {
        linux::remove(service, account)
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (service, account);
        bail!("此平台不支持桌面凭据存储")
    }
}

/// Recover bytes protected for this OS user.
pub fn unprotect(service: &str, account: &str, protected: &str) -> Result<Vec<u8>> {
    validate(service, account, 0)?;
    ensure!(!protected.is_empty(), "凭据句柄为空");
    #[cfg(windows)]
    {
        win_dpapi::unprotect(service, account, protected)
    }
    #[cfg(target_os = "macos")]
    {
        macos::unprotect(service, account, protected)
    }
    #[cfg(target_os = "linux")]
    {
        linux::unprotect(service, account, protected)
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (service, account, protected);
        bail!("此平台不支持桌面凭据存储")
    }
}

fn validate(service: &str, account: &str, secret_len: usize) -> Result<()> {
    ensure!(
        !service.is_empty() && service.len() <= MAX_ACCOUNT_BYTES,
        "服务名必须为 1..=256 字节"
    );
    ensure!(
        !account.is_empty() && account.len() <= MAX_ACCOUNT_BYTES,
        "账户名必须为 1..=256 字节"
    );
    for (kind, value) in [("服务名", service), ("账户名", account)] {
        ensure!(!value.starts_with('-'), "{kind}不能以连字符开头");
        ensure!(
            !value.chars().any(char::is_control),
            "{kind}不能包含控制字符"
        );
    }
    ensure!(secret_len <= MAX_SECRET_BYTES, "凭据不能超过 65536 字节");
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "linux", test))]
fn keychain_handle(service: &str, account: &str) -> String {
    let digest = Sha256::digest(format!("dfy-secrets-v1\0{service}\0{account}").as_bytes());
    format!("keychain-v1:{}", hex::encode(digest))
}

#[cfg(windows)]
mod win_dpapi {
    use super::*;
    use windows::Win32::Foundation::LocalFree;
    use windows::Win32::Foundation::HLOCAL;
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB,
    };

    fn entropy(service: &str, account: &str) -> Zeroizing<Vec<u8>> {
        Zeroizing::new(Sha256::digest(format!("dfy-dpapi-v1\0{service}\0{account}")).to_vec())
    }

    pub fn protect(service: &str, account: &str, plaintext: &[u8]) -> Result<String> {
        let input = Zeroizing::new(plaintext.to_vec());
        let entropy = entropy(service, account);
        let source = CRYPT_INTEGER_BLOB {
            cbData: input.len() as u32,
            pbData: input.as_ptr() as *mut u8,
        };
        let entropy_blob = CRYPT_INTEGER_BLOB {
            cbData: entropy.len() as u32,
            pbData: entropy.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        // DPAPI copies both inputs before returning; output is LocalFree-owned.
        unsafe {
            CryptProtectData(
                &source,
                None,
                Some(&entropy_blob),
                None,
                None,
                0,
                &mut output,
            )
            .context("Windows DPAPI 加密失败")?;
        }
        let bytes = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) };
        let result = hex::encode(bytes);
        unsafe {
            let _ = LocalFree(Some(HLOCAL(output.pbData as *mut _)));
        }
        Ok(result)
    }

    pub fn unprotect(service: &str, account: &str, protected: &str) -> Result<Vec<u8>> {
        ensure!(
            protected.len() <= MAX_SECRET_BYTES * 2 + 16,
            "DPAPI 密文过长"
        );
        let input = Zeroizing::new(hex::decode(protected).context("DPAPI 密文不是合法 hex")?);
        let entropy = entropy(service, account);
        let source = CRYPT_INTEGER_BLOB {
            cbData: input.len() as u32,
            pbData: input.as_ptr() as *mut u8,
        };
        let entropy_blob = CRYPT_INTEGER_BLOB {
            cbData: entropy.len() as u32,
            pbData: entropy.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptUnprotectData(
                &source,
                None,
                Some(&entropy_blob),
                None,
                None,
                0,
                &mut output,
            )
            .context("Windows DPAPI 解密失败（可能不是当前用户或文件已损坏）")?;
        }
        if output.pbData.is_null() {
            unsafe {
                let _ = LocalFree(Some(HLOCAL(output.pbData as *mut _)));
            }
            bail!("Windows DPAPI 返回空密文");
        }
        let result =
            unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
        unsafe {
            std::ptr::write_bytes(output.pbData, 0, output.cbData as usize);
            let _ = LocalFree(Some(HLOCAL(output.pbData as *mut _)));
        }
        Ok(result)
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use std::ffi::c_void;
    use std::ptr;

    type CFTypeRef = *const c_void;
    type CFDictionaryRef = *const c_void;
    type CFDataRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFIndex = isize;

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        static kSecClass: CFTypeRef;
        static kSecClassGenericPassword: CFTypeRef;
        static kSecAttrService: CFTypeRef;
        static kSecAttrAccount: CFTypeRef;
        static kSecValueData: CFTypeRef;
        static kSecReturnData: CFTypeRef;
        static kSecMatchLimit: CFTypeRef;
        static kSecMatchLimitOne: CFTypeRef;
        fn SecItemAdd(attributes: CFDictionaryRef, result: *mut CFTypeRef) -> i32;
        fn SecItemUpdate(query: CFDictionaryRef, changes: CFDictionaryRef) -> i32;
        fn SecItemCopyMatching(query: CFDictionaryRef, result: *mut CFTypeRef) -> i32;
        fn SecItemDelete(query: CFDictionaryRef) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFBooleanTrue: CFTypeRef;
        fn CFStringCreateWithBytes(
            allocator: CFTypeRef,
            bytes: *const u8,
            length: CFIndex,
            encoding: u32,
            is_external_boolean: u8,
        ) -> CFStringRef;
        fn CFDataCreate(allocator: CFTypeRef, bytes: *const u8, length: CFIndex) -> CFDataRef;
        fn CFDictionaryCreate(
            allocator: CFTypeRef,
            keys: *const CFTypeRef,
            values: *const CFTypeRef,
            count: CFIndex,
            key_callbacks: CFTypeRef,
            value_callbacks: CFTypeRef,
        ) -> CFDictionaryRef;
        fn CFDictionaryGetValue(dictionary: CFDictionaryRef, key: CFTypeRef) -> CFTypeRef;
        fn CFDataGetLength(data: CFDataRef) -> CFIndex;
        fn CFDataGetBytePtr(data: CFDataRef) -> *const u8;
        fn CFRelease(value: CFTypeRef);
    }

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x08000100;

    struct Owned(CFTypeRef);
    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0) };
        }
    }

    fn string(value: &str) -> Owned {
        Owned(unsafe {
            CFStringCreateWithBytes(
                ptr::null(),
                value.as_ptr(),
                value.len() as CFIndex,
                K_CF_STRING_ENCODING_UTF8,
                0,
            )
        })
    }

    fn data(value: &[u8]) -> Owned {
        Owned(unsafe { CFDataCreate(ptr::null(), value.as_ptr(), value.len() as CFIndex) })
    }

    fn dictionary(entries: &[(CFTypeRef, CFTypeRef)]) -> Owned {
        let keys: Vec<CFTypeRef> = entries.iter().map(|entry| entry.0).collect();
        let values: Vec<CFTypeRef> = entries.iter().map(|entry| entry.1).collect();
        Owned(unsafe {
            CFDictionaryCreate(
                ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                entries.len() as CFIndex,
                ptr::null(),
                ptr::null(),
            )
        })
    }

    /// kSecClassGenericPassword 的属性字典。
    ///
    /// 键必须用 CoreFoundation 自带的常量：手写的 "genp" 字符串不是
    /// kSecClassGenericPassword（后者是 FourCC 数字对象），Security 框架会把它
    /// 当成非法属性直接 abort（进程收到 SIGTRAP，不是可捕获的错误）。
    fn query(service: &str, account: &str) -> Owned {
        let service = string(service);
        let account = string(account);
        dictionary(&[
            (unsafe { kSecClass }, unsafe { kSecClassGenericPassword }),
            (unsafe { kSecAttrService }, service.0),
            (unsafe { kSecAttrAccount }, account.0),
        ])
    }

    fn boolean(_value: bool) -> Owned {
        Owned(unsafe { kCFBooleanTrue })
    }

    fn status_error(operation: &str, status: i32) -> anyhow::Error {
        // errSecInteractionNotAllowed：钥匙串已锁或进程不在用户登录会话里（例如 SSH、
        // 后台 launchd 任务）。影响被控端「保存并后台启动」这一主要路径，所以给出可执行的提示。
        if status == -25308 {
            return anyhow::anyhow!(
                "Keychain {operation}失败（OSStatus {status}：需要用户交互）：当前会话没有解锁钥匙串。\
                 请在大肥鱼远程的图形界面里操作（被控端 → 保存并后台启动），\
                 或在「钥匙串访问」里确认 login 钥匙串已解锁后再试"
            );
        }
        anyhow::anyhow!("Keychain {operation}失败（OSStatus {status}）；请确认当前用户钥匙串已解锁")
    }

    pub fn protect(service: &str, account: &str, plaintext: &[u8]) -> Result<String> {
        let query = query(service, account);
        let secret = data(plaintext);
        let mut result = ptr::null();
        // SecItemAdd 需要 class + 账号 + 数据；现有的 query 只带定位属性。
        let service_key = string(service);
        let account_key = string(account);
        let add = dictionary(&[
            (unsafe { kSecClass }, unsafe { kSecClassGenericPassword }),
            (unsafe { kSecAttrService }, service_key.0),
            (unsafe { kSecAttrAccount }, account_key.0),
            (unsafe { kSecValueData }, secret.0),
        ]);
        let status = unsafe { SecItemAdd(add.0, &mut result) };
        if !result.is_null() {
            unsafe { CFRelease(result) };
        }
        if status == -25299 {
            // errSecDuplicateItem: update the existing generic-password item.
            let changes = dictionary(&[(unsafe { kSecValueData }, secret.0)]);
            let status = unsafe { SecItemUpdate(query.0, changes.0) };
            ensure!(status == 0, "{}", status_error("更新", status));
        } else {
            ensure!(status == 0, "{}", status_error("写入", status));
        }
        Ok(keychain_handle(service, account))
    }

    pub fn remove(service: &str, account: &str) -> Result<()> {
        let query = query(service, account);
        let status = unsafe { SecItemDelete(query.0) };
        // errSecItemNotFound is already the desired state.
        ensure!(
            status == 0 || status == -25300,
            "{}",
            status_error("删除", status)
        );
        Ok(())
    }

    pub fn unprotect(service: &str, account: &str, handle: &str) -> Result<Vec<u8>> {
        ensure!(
            handle == keychain_handle(service, account),
            "Keychain 凭据句柄与账户不匹配"
        );
        let return_data = boolean(true);
        let service = string(service);
        let account = string(account);
        let entries = [
            (unsafe { kSecClass }, unsafe { kSecClassGenericPassword }),
            (unsafe { kSecAttrService }, service.0),
            (unsafe { kSecAttrAccount }, account.0),
            (unsafe { kSecReturnData }, return_data.0),
            (unsafe { kSecMatchLimit }, unsafe { kSecMatchLimitOne }),
        ];
        let query = dictionary(&entries);
        let mut result = ptr::null();
        let status = unsafe { SecItemCopyMatching(query.0, &mut result) };
        ensure!(status == 0, "{}", status_error("读取", status));
        let dictionary = Owned(result);
        let secret = unsafe { CFDictionaryGetValue(dictionary.0, kSecValueData) };
        ensure!(!secret.is_null(), "Keychain 没有返回密码数据");
        let length = unsafe { CFDataGetLength(secret) };
        ensure!(
            length >= 0 && length as usize <= MAX_SECRET_BYTES,
            "Keychain 密码数据长度非法"
        );
        let bytes = unsafe { CFDataGetBytePtr(secret) };
        ensure!(!bytes.is_null(), "Keychain 密码数据为空");
        let copy =
            Zeroizing::new(unsafe { std::slice::from_raw_parts(bytes, length as usize) }.to_vec());
        Ok(copy.to_vec())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Command, Stdio};

    pub fn protect(service: &str, account: &str, plaintext: &[u8]) -> Result<String> {
        let encoded = format!("dfy-secrets-linux-v1:{}", hex::encode(plaintext));
        let mut child = Command::new("secret-tool")
            .args([
                "store",
                "--label=Dafeiyu Remote Host",
                "service",
                service,
                "account",
                account,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .context(
                "无法启动 secret-tool：请安装 libsecret-tools（如 apt install libsecret-tools）",
            )?;
        let secret = Zeroizing::new(encoded);
        let write_result = child
            .stdin
            .take()
            .expect("piped stdin")
            .write_all(secret.as_bytes());
        let output = child.wait_with_output();
        write_result.context("向 secret-tool 传递凭据失败")?;
        let output = output.context("等待 secret-tool 失败")?;
        check_status(output.status, "保存")?;
        if !output.stderr.is_empty() {
            bail!(
                "secret-tool 保存失败：{}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        Ok(keychain_handle(service, account))
    }

    pub fn remove(service: &str, account: &str) -> Result<()> {
        let output = Command::new("secret-tool")
            .args(["clear", "service", service, "account", account])
            .output()
            .context("无法启动 secret-tool 回滚删除")?;
        if output.status.success() {
            return Ok(());
        }
        // libsecret reports a missing item as a failed clear; that is already the
        // desired rollback state. Do not suppress locked-keychain or I/O failures.
        let detail = String::from_utf8_lossy(&output.stderr);
        if detail.to_ascii_lowercase().contains("no matching")
            || detail.to_ascii_lowercase().contains("not found")
        {
            Ok(())
        } else {
            check_status(output.status, "回滚删除")?;
            unreachable!("check_status returns an error for a failed status")
        }
    }

    pub fn unprotect(service: &str, account: &str, handle: &str) -> Result<Vec<u8>> {
        ensure!(
            handle == keychain_handle(service, account),
            "secret-tool 凭据句柄与账户不匹配"
        );
        let output = Command::new("secret-tool")
            .args(["lookup", "service", service, "account", account])
            .output()
            .context(
                "无法启动 secret-tool：请安装 libsecret-tools（如 apt install libsecret-tools）",
            )?;
        check_status(output.status, "读取")?;
        ensure!(
            !output.stdout.is_empty(),
            "secret-tool 未找到凭据（钥匙串可能已锁定或档案属于其他用户）"
        );
        let mut secret = Zeroizing::new(output.stdout);
        ensure!(
            secret.len() <= MAX_SECRET_BYTES * 2 + 64,
            "secret-tool 返回的凭据过长"
        );
        if secret.last() == Some(&b'\n') {
            secret.pop();
            if secret.last() == Some(&b'\r') {
                secret.pop();
            }
        }
        let prefix = "dfy-secrets-linux-v1:";
        let text = std::str::from_utf8(&secret).context("secret-tool 凭据不是合法文本")?;
        ensure!(text.starts_with(prefix), "secret-tool 凭据格式不受支持");
        let decoded = Zeroizing::new(hex::decode(&text[prefix.len()..])?);
        ensure!(
            decoded.len() <= MAX_SECRET_BYTES,
            "secret-tool 凭据解码后过长"
        );
        Ok(decoded.to_vec())
    }

    fn check_status(status: std::process::ExitStatus, operation: &str) -> Result<()> {
        if status.success() {
            return Ok(());
        }
        let detail = match status.signal() {
            Some(signal) => format!("被信号 {signal} 终止"),
            None => format!("退出码 {}", status.code().unwrap_or(-1)),
        };
        bail!("secret-tool {operation}失败（{detail}）；请安装 libsecret-tools，并确认当前桌面钥匙串已解锁")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_validation_rejects_empty_control_and_oversized_values() {
        assert!(validate("svc", "user", 1).is_ok());
        assert!(validate("", "user", 1).is_err());
        assert!(validate("svc", "bad\nname", 1).is_err());
        assert!(validate("svc", "--option", 1).is_err());
        assert!(validate("svc", &"x".repeat(257), 1).is_err());
        assert!(validate("svc", "user", MAX_SECRET_BYTES + 1).is_err());
        assert!(validate("", "user", 0).is_err());
        assert!(validate("svc", "bad\naccount", 0).is_err());
    }

    #[test]
    fn handles_are_stable_bound_and_not_plaintext() {
        let first = keychain_handle("service", "account");
        assert_eq!(first, keychain_handle("service", "account"));
        assert_ne!(first, keychain_handle("service", "other"));
        assert!(first.starts_with("keychain-v1:"));
        assert_eq!(first.len(), "keychain-v1:".len() + 64);
    }
}
