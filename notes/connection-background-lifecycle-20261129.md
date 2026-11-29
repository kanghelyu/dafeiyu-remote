# 连接保存、后台被控端与平台生命周期验收（E25）

记录日期：2026-11-29。代码基线：`08fafb58f669506bc10d71f2b5098e1d09f769cf`（`feat(ui): allow 6-char passwords and simplify manager login flow`）；本阶段改动已提交为 `02a107c782ad60a010f6a4069212b8eb540a10e0` 并推送到 `origin/main`。本文记录本阶段实现、最终回归和本机 Windows 安装验收；未覆盖的真机、自启动恢复、锁屏、签名与公开发布边界继续保留。

## 1. 实现范围

### 1.1 桌面 Manager 与 Android 设备保存

- 桌面 `dfy-manager` 与 Android 查看端均持久化设备元数据；用户勾选记住会话口令后，桌面经 `dfy-secrets` 保存，Android 将密文与元数据分开保存。
- 桌面后端：Windows DPAPI；macOS Keychain；Linux `secret-tool`。Windows 档案保存 DPAPI 密文，macOS/Linux 档案保存不透明安全存储句柄。解密、句柄校验或口令策略校验失败时回到会话口令输入，不把损坏凭据当作可连接状态。
- Android 后端：`AndroidKeyStore` 中的 256 位 AES 密钥，`AES/GCM/NoPadding`，12 字节 IV、16 字节认证标签；设备元数据与密文分表保存。解密或校验失败时要求重新输入。
- 两端支持一键重连、收藏、重命名和删除；收藏优先，其余按最近使用排序。Android 最多保存 64 台设备。Android `allowBackup=false`，并配置备份/设备迁移排除规则；这不等于已验证所有 OEM 的备份实现。
- 统一术语为“被控端 / 主机地址 / 会话口令”。策略为至少 6 个 Unicode 标量、最多 1024 个 UTF-8 字节、非全空白；生成口令仍为高熵随机口令。Android 标签由“16位随机生成”改为“至少6位，可修改”。
- 相关实现：[Manager](../crates/dfy-manager/src/main.rs)、[dfy-secrets](../crates/dfy-secrets/src/lib.rs)、[Android 凭据存储](../android/app/src/main/java/remote/dafeiyu/ViewerCredentialStore.kt)、[口令校验](../crates/dfy-transport/src/auth.rs)。

### 1.2 桌面后台被控端与登录自启动

`dfy host` 提供 `save / run / start / stop / status` 和 `startup enable|disable|status`。`save` 只从 stdin 接收会话口令并加密保存；`run` 前台运行；`start` 脱离 Manager 独立后台运行并记录日志/PID；`stop` 只停止受管后台进程，不删除自启动注册；`status --json` 同时报告进程与自启动注册状态。Manager 的 Host 操作在后台线程执行，不阻塞 UI。

登录自启动均为当前用户、登录后的机制，不是登录前服务：

- Windows：每用户计划任务，登录触发；任务 XML 含异常重启设置，以最低权限交互令牌运行。
- Linux：用户 systemd unit（`~/.config/systemd/user/dfy-host.service`）。
- macOS：用户 LaunchAgent（`~/Library/LaunchAgents/remote.dafeiyu.host.plist`）。

默认稳定数据根为：

| 平台 | 数据根 |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Dafeiyu Remote` |
| macOS | `~/Library/Application Support/Dafeiyu Remote` |
| Linux | 绝对 `XDG_CONFIG_HOME/Dafeiyu Remote`，否则 `~/.config/Dafeiyu Remote` |

Manager 的旧设备/中继文件采用 `create-new` 迁移，目标已存在时不覆盖。旧 `dfy-host.toml` 不自动迁移或重加密：canonical config path 参与 DPAPI account 绑定，改变路径会使既有密文无法按原 account 解密；需用户确认新路径后显式重新保存，不能静默改写旧档案。

相关实现：[Host 命令](../crates/dfy-cli/src/host_lifecycle.rs)、[Host 档案模型](../crates/dfy-lifecycle/src/lib.rs)、[Manager 数据根](../crates/dfy-manager/src/main.rs)。

### 1.3 Windows 锁屏与交互桌面安全

- 仅以 `OpenInputDesktop` 的 `DESKTOP_READOBJECTS` 和 `GetUserObjectInformationW(UOI_NAME)` 只读检查当前输入桌面，只接受 `Default`。
- 非交互桌面时暂停采集、拒绝输入并清理本地按住状态；交互桌面恢复时请求关键帧。
- 不调用 `SwitchDesktop`，不向 Secure Desktop 注入，不尝试绕过 UAC/UIPI。提权目标仍可能被 UIPI 拒绝。
- 本阶段没有物理锁屏实测；上述内容是代码/单测范围，不是锁屏、UAC 或 RDP 真机验收。

相关实现：[桌面只读检测](../crates/dfy-capture/src/session.rs)、[采集暂停/恢复](../crates/dfy-session/src/capture_loop.rs)、[输入拒绝/释放](../crates/dfy-input/src/win.rs)。

### 1.4 Android 保活与授权边界

- 开机提醒为可选项；`BOOT_COMPLETED` receiver 只发提醒，不自动恢复采集或会话。
- `WAKE_LOCK` 与 `mediaProjection` typed foreground service、常驻通知已接入。Android 14+ 使用前台服务类型；Android 15+ 对从开机位置启动 `mediaProjection` 前台服务有限制。
- 重启或进程死亡后，MediaProjection 必须重新授权，不能复用旧授权恢复采集。
- 无障碍手势用于已明确授权的交互操作，不等于安全锁屏控制，也不绕过 Android 安全桌面。
- 尚未在 Android 真机验证开机提醒、厂商省电策略、进程死亡/重启、权限撤销与恢复。

相关实现：[Manifest](../android/app/src/main/AndroidManifest.xml)、[开机提醒](../android/app/src/main/java/remote/dafeiyu/BootReceiver.kt)、[前台服务](../android/app/src/main/java/remote/dafeiyu/RemoteService.kt)、[Host 偏好](../android/app/src/main/java/remote/dafeiyu/HostPreferences.kt)。

## 2. 已有验收证据

### 2.1 Windows 隔离 Host 生命周期

环境：Windows 11 x64，本轮源码构建的 Debug `target/debug/dfy.exe` / `dfy-manager.exe`。测试目录 `.tmp/lifecycle-integration-20261129`，使用合成会话口令与 `127.0.0.1:32123`；合成口令不在本文复述。

可复核入口：

```powershell
$repo = 'D:\agent working\dafeiyu'
$test = Join-Path $repo '.tmp\lifecycle-integration-20261129'
$dfy = Join-Path $repo 'target\debug\dfy.exe'
& $dfy host status --json --config "$test\dfy-host.toml"
powershell -NoProfile -File "$test\launch-manager.ps1"
```

实际观察：Manager 显示“被控端正在运行 · 可连接”，能恢复已加密保存的会话口令并在后台运行；点击可见的“停止后台”后显示“后台未运行”。独立 `dfy host status --json` 复核为 `running:false`、`pid:null`、`startup_registered:false`。证据为 `.tmp/lifecycle-integration-20261129/manager-ui.png` 与 `dfy-host.toml.dfy-host.log`。

边界：未修改真实用户启动项/服务，未启用虚拟显示；没有实际注册/注销自启动，也没有杀死计划任务进程验证异常重启。该结果只覆盖隔离配置下的保存、解密恢复、后台启动和停止，不覆盖 macOS/Linux 安全存储或自启动实机、登录前运行、长稳及真实用户安装路径。

### 2.2 Android 最终 Debug 回归与产物

环境：Windows，`JAVA_HOME='D:/agent working/jdk-17'`，`ANDROID_SDK_ROOT` / `ANDROID_HOME='D:/agent working/AndroidSdk'`，`PATH` 加入 JDK `bin`。

```bash
export JAVA_HOME='D:/agent working/jdk-17'
export ANDROID_SDK_ROOT='D:/agent working/AndroidSdk'
export ANDROID_HOME="$ANDROID_SDK_ROOT"
export PATH="$JAVA_HOME/bin:$PATH"
cd 'D:/agent working/dafeiyu/android'
./gradlew :app:testDebugUnitTest :app:lintDebug :app:assembleDebug --offline
```

结果：退出 0。XML 实测 9 个测试类、40 tests、0 failures、0 errors、0 skipped；lint 0 errors、28 warnings。XML 位于 `android/app/build/test-results/testDebugUnitTest/`，lint 报告位于 `android/app/build/reports/lint-results-debug.txt`。

最终 Debug APK 正确路径为 `android/app/build/outputs/apk/debug/app-debug.apk`，15,125,936 字节，SHA-256：

```text
ebf124943c82de0546f9e59dc37095aa2d6cec86e52818ba70fe37ae155e49dd
```

最终 APK 重新安装到 API36 x86_64 模拟器 `emulator-5554`，强制停止后重新启动，并实际目视及读取 UI XML。主界面显示“大肥鱼远程 · Android 被控端”“进入查看端”“会话口令（至少 6 位，可修改）”，没有“16 位”标签。证据：

- `.tmp/connection-background-20261129/android-final.png`：SHA-256 `31478325ba88bb4440d91d28a14802fc8eedeb679b33e1a3529634ccb2ed15cc`。
- `.tmp/connection-background-20261129/android-final.xml`：SHA-256 `c7daaa4d9cb7eb86e334fd23980bea8dbe4bfe963c9bcd8bc3e1b81fd99cea12`。

此前完整 UI/会话流程仍只对应旧哈希 `941d81156f1340d0ce7f9305a04ca22c5499c85e7a7e768b9eaa62a8a08fd518`，不能冒充最终包完整验收。最终截图只证明模拟器宿主表单文案；Debug 包不是签名发布包，也不是真机、持久化重连或厂商保活验收。

### 2.3 Rust 最终回归

Windows 执行：

```bash
cd 'D:/agent working/dafeiyu'
cargo test --manifest-path Cargo.toml --workspace --locked
```

最终结果为 54 个测试/文档组、629 passed、0 failed、8 ignored。Manager 定向回归为 19 passed / 0 failed；strict Clippy `-D warnings` 与 `cargo fmt --all -- --check` 通过。完整日志 `.tmp/windows-current-20261129/rust-final-validation.log` 的 SHA-256 为 `5a1251532b26a285de9bf5688a39848f0ababa125ed10fc4dc5f567274b85d19`。

此前 42 suites / 618 passed 的结果保留为中间轮次，不再作为本阶段最终数字。自动测试不替代真机、跨机、安装或锁屏验收。

### 2.4 MSRV 未解决项

`Cargo.toml` 仍声明 Rust 1.75，但本机只有 `rustc 1.100.0` / `cargo 1.100.0`，没有 1.75 工具链。按 `Cargo.lock` 锁定包版本逐项读取 `[package].rust-version` 元数据，测得 94 个锁定依赖声明高于 1.75，包括：

- `windows 0.62.2`：1.82；
- `zeroize` / `cpal` / `quinn` / `tokio` / `clap` / `rand`：1.85；
- `zbus 5.19.0`：1.87；
- `calloop 0.14.5`：1.86；
- `time 0.3.55`：1.88；
- `uuid 1.29.3`：1.89。

这是未解决的依赖/MSRV 问题。没有 1.75 工具链实测，不能写 MSRV 通过；提高声明或降级依赖仍需另行决策与验证。

### 2.5 Windows 0.2.2 覆盖安装与实际界面验收

更新前本机为 0.2.0，安装根 `C:/Users/21903/AppData/Local/Programs/Dafeiyu Remote`，HKCU 卸载项 `{9DB56B13-75D0-4D95-A0E7-DF9E6294B984}_is1`。旧二进制 SHA-256：

| 文件 | 旧 SHA-256 |
| --- | --- |
| Manager | `EF0D3701A7C81DF2D253E34C4664F4AFBF1B4544827751363994ACDA65258DD9` |
| dfy | `2BB01A7986E8620ECBD7CA40453F178AAD79896AECEB2186EAFF72DDA28CF46E` |
| relay | `6A674077A8D197A89B57A5FC4D4C7DD18E02697B89BDB58A32D73B1775BF9AE3` |

本机没有可用 MSVC `cl.exe`，最终使用受支持的 `x86_64-pc-windows-gnu` Release target；三个业务 payload 均验证为 x64 PE32+。Inno Setup 生成的 bootstrap 为 x86，属于正常安装器结构，不作为业务二进制架构。

```bash
cargo build --manifest-path 'D:/agent working/dafeiyu/Cargo.toml' \
  --release --locked -p dfy-cli -p dfy-relay -p dfy-manager
bash 'D:/agent working/dafeiyu/packaging/windows/build-installer.sh' \
  --binary-dir 'D:/agent working/dafeiyu/target/release' \
  --target x86_64-pc-windows-gnu --version 0.2.2 \
  --output-dir 'D:/agent working/dafeiyu/.tmp/windows-current-20261129'
```

安装器 `.tmp/windows-current-20261129/dafeiyu-0.2.2-windows-x86_64-setup.exe` 为 13,568,861 字节，SHA-256 `c118b9c0ba99b2e185e7b5316073ff6b12eb2b2c83350ea91463c3f350dae1d2`。以 HKCU 用户级 `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART` 覆盖安装，日志为 `.tmp/windows-current-20261129/install-final.log`：RestartManager 未发现文件占用，`Installation process succeeded`，无需重启。

安装后注册表 `DisplayName=Dafeiyu Remote 0.2.2`、`DisplayVersion=0.2.2`、`InstallLocation=C:\Users\21903\AppData\Local\Programs\Dafeiyu Remote\`。`dfy --version` 与 `dfy-relay --version` 均为 0.2.2。桌面和开始菜单快捷方式均指向已安装 `dfy-manager.exe`，工作目录正确。

| 最终 payload | SHA-256 |
| --- | --- |
| `dfy.exe` | `baa7d4effae6bdf3bb224da318adc9501703fd4d4f2309bf536fa451482bfede` |
| `dfy-relay.exe` | `edb49cfeeb19b4fa1a59fb9e100e1ebb6e3965f25ce071bcf6bfbdcddf6cf4aa` |
| `dfy-manager.exe` | `5a2bc95b70ad5ca9009716ac7d33698be7bb8f884d92dc905fc799dcb03a6403` |

三个已安装文件与 `target/release` 对应文件哈希一致。稳定数据根 `C:\Users\21903\AppData\Local\Dafeiyu Remote` 已实际创建；未对整个用户目录做递归穷举，因此不作“其它位置绝无旧配置”的结论。

实际启动安装版 Manager 并逐页目视：设备页显示“至少 6 个字符”、默认勾选保存口令和系统安全存储说明；被控端页可选登录后自启动并明确提示不提供登录前、锁屏或 UAC 安全桌面控制；中继页未配置时明确说明直连不受影响；虚拟显示页明确说明 IddCx 后端不可用但物理桌面可用。

首次诊断复现了一个启动竞态：目录创建事件为 `2026-11-29T11:41:47.488+08:00`，Manager 初始诊断却把刚创建的目录显示“需关注”，手动重查后恢复“正常”。修复方式是首次诊断前同步创建默认数据目录，Unix 目录权限为 0700，并新增 `default_data_directory_is_created_without_legacy_file` 回归；显式自定义路径行为不变。随后重建、重装并重新启动最终 Manager，首次进入诊断直接显示 `3 / 5` 与“配置目录：正常”，没有点击“重新检查”。

最终证据：

- `.tmp/windows-current-20261129/installed-manager-diagnostics-final.png`：SHA-256 `3e3f1755ab31975d630df8ef9cf37ec63a1a7cdb0bf6525d175b0c3fca36ecc9`。
- `.tmp/windows-current-20261129/installed-manager-diagnostics-final.txt`：SHA-256 `7b2801b6f7715f220cfd164f887ffd4c1a8cd77851939b8b4a6075c189fa4f36`。
- `.tmp/windows-current-20261129/BUILD-INFO-windows-x86_64.txt`：SHA-256 `5ccdc16e389a44c8ab554fc2932e72c3ef26049decbe20ed1e00e2066a6e8fca`。

该结果证明本机 0.2.2 安装包覆盖安装、已安装载荷身份和实际 Manager 界面通过；不证明代码签名、Apple 公证、公开发布、真实用户登录自启动、计划任务异常重启、锁屏/UAC/RDP 控制或虚拟屏创建。

## 3. 不能外推与待补项

- Windows 物理锁屏、UAC Secure Desktop、UIPI 提权目标、RDP/无人值守会话未实测。
- macOS Keychain、Linux secret-tool、用户 systemd、LaunchAgent 的保存/解密/启停/异常恢复未实机验收。
- Windows 计划任务的自启动注册、注销与异常重启未在真实用户环境测试；隔离验收结束时保持未注册。
- Android 真机、开机提醒、进程死亡/重启后重新授权、Android 15+ 开机启动限制、厂商保活与权限撤销未实测。
- Android 最终哈希 APK 已补 API36 模拟器宿主表单截图/XML；设备保存/重连与厂商保活仍未由真机验收。
- Windows 最终 Rust 回归和本机 0.2.2 覆盖安装已补；MSRV 1.75 未解决，当前锁定依赖要求高于 1.75。
- 未启用虚拟显示，未取得公网/跨物理机/长稳/签名发布验收。历史证据继续保留，不与本阶段结果混用。
