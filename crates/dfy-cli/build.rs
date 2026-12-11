// SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
//! Windows \u9ed8\u8ba4\u4e3b\u7ebf\u7a0b\u6808\u53ea\u6709 1 MiB\u3002`selftest` / `demo-*` \u4f1a\u5728\u540c\u4e00\u4e2a future \u91cc\u518d\u653e\u4e0b
//! \u4e00\u6574\u5957\u8fdb\u7a0b\u5185 Agent + Client\uff08QUIC \u7aef\u70b9\u3001\u7f16\u89e3\u7801\u5668\u3001\u91c7\u96c6\u5668\uff09\u3002debug \u6784\u5efa\u4e0b\u4e00\u5c42\u5c42\u7684
//! async \u72b6\u6001\u673a\u5e27\u8d85\u8fc7 1 MiB\uff0c_CI \u4e0a\u4f1a\u4ee5 STATUS_STACK_OVERFLOW (0xC00000FD) \u9000\u51fa\u3002
//! \u8fd9\u91cc\u628a\u53ef\u6267\u884c\u6587\u4ef6\u7684\u7ebf\u7a0b\u6808\u9884\u7559\u63d0\u5230 16 MiB\uff0c\u4e0d\u518d\u4f9d\u8d56\u5bbf\u4e3b\uff08\u5c24\u5176\u662f CI
//! runner\uff09\u7684\u9ed8\u8ba4\u4e3b\u7ebf\u7a0b\u6808\u5927\u5c0f\u3002
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // GNU（x86_64-w64-mingw32-gcc）要 `-Wl,--stack,N`，MSVC（CI 的
        // windows-latest）要 `/STACK:N`；两者互不识别对方的写法，所以按目标的链接器分开。
        let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
        if msvc {
            println!("cargo:rustc-link-arg-bins=/STACK:16777216");
        } else {
            println!("cargo:rustc-link-arg-bins=-Wl,--stack,16777216");
        }
    }
}
