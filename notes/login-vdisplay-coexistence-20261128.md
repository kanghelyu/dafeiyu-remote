# 最简登录与显示共存验证（2026-11-28）

## 基线

- 产品：大肥鱼远程，版本 `0.2.2`。
- 拉取的远端 macOS 基线：`08fafb58f669506bc10d71f2b5098e1d09f769cf`，提交说明 `feat(ui): allow 6-char passwords and simplify manager login flow`。
- 本轮改动位于该基线上的未提交工作区。`notes/HANDOFF.md` 的远端变化未修改或恢复。
- 未提交、未推送，未更新公开 Release。
- 关键源码 SHA-256：共享口令校验 `11474255f3b0c9cac2d83986e731364104098816942523b365e53e91e590c5b6`；显示器坐标 `8f0dd1834e3cf6dfe2b980d4c013921bd8543b72bca458018189fc7af34017e0`；三端续验后的 Agent 接线 `dc177dca6e8102df511d1155ec7cdbc0c160e5d0b2009bc08133a4c3461cf39b`；Manager 几何更新修复 `3757fd06ab5446373c3ee522857831c84c0173ec76a5430f816d0c5a3c52af01`；强化 Xvfb 共存测试 `115a2582354f07bf44d7f91f86f7829880934dd3adccf1d0e0d1497fe1db90a2`。

## 实现

### 登录

- `crates/dfy-transport/src/auth.rs` 统一口令策略：至少 6 个 Unicode 标量值、UTF-8 不超过 1024 字节、不能全为空白。
- CLI、Manager 和 Android 宿主复用同一 Rust 校验；Android Kotlin 表单按 code point 执行同样规则。
- Manager 默认生成 16 字符口令，仅通过子进程 stdin 传递，不放入命令行参数或设备书签。
- 不改变 protobuf 或 auth-v2 wire version。
- Android 证书指纹改为可选：留空不固定服务器身份；非空输入必须规范化为 64 位十六进制，并继续严格校验 SPKI pin。
- Android 表单明示“选填；留空不验证服务器身份”，不再声称留空仍验证服务器身份。

### 显示器与输入

- Windows：`SendInput` 绝对移动先按采集帧尺寸映射到所选显示器局部像素，再加上显示器原点，最后归一化到虚拟桌面；支持副屏、负原点和越界钳制。
- macOS：`CGEvent` 使用所选显示器逻辑点矩形；物理显示器尺寸按 96 DPI 参考与实测 DPI 转换，支持 Retina、副屏和负原点。
- Linux：托管桌面继续使用每 Agent 1–16 块独立 Xvfb，不改变进程 `DISPLAY`；采集和输入显式绑定选定端点。
- `dfy-vdisplay` 新增 `GEOMETRY` 能力位；Manager 正确区分几何缩放与动态刷新率/DPI 热改。独立复审发现几何缩放入口仍提交全局草稿中的刷新率/DPI，已改为保留所选显示原有刷新率、DPI 和名称，只应用草稿宽高，并加入回归测试。

## 已执行验证

### Windows

```text
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

三项均退出 0。全 workspace 为 50 个测试/文档组，596 通过、0 失败、8 ignored；strict Clippy 通过。输出留存于 `.tmp/login-vdisplay-20261128/windows-final-validation.txt`，SHA-256 `0a2c57631d08b088d1f379b5b53468b52d65447586d1dc30870a129ba7d9793a`。新增覆盖包括六字符 Unicode 口令、真实六字符 QUIC auth-v2、副屏/负原点/分辨率变化/越界输入映射、Retina 转换、Android 可选 pin 和 malformed pin 拒绝，以及 Manager 仅几何更新时保留刷新率/DPI/名称。

### Android

Windows JDK 17 + Android SDK/NDK：

```text
./gradlew :app:testDebugUnitTest :app:lintDebug :app:assembleDebug --offline
```

`BUILD SUCCESSFUL`；37 tests，0 failures/errors/skipped；lint 0 errors/19 warnings。arm64-v8a 与 x86_64 Release 原生库重建并复制，JNI 符号检查通过。这里记录的是两处指针修复前的首次构建快照，不能作为最终包哈希：

- 首次 Debug APK SHA-256：`49e3a0a5f86d45d768ee2622ff890b10a14eab205ae411442aa6b8bb3aefcbb8`（已被最终包替代）。

API36 x86_64 模拟器 `emulator-5556`（1080×2400，density 420）完成表单目视和 XML 检查：

- 5 字符口令显示“口令至少 6 个字符（UTF-8 不超过 1024 字节）且不能全为空白”。
- `abc123` 进入系统 MediaProjection 权限对话框；此次未授予权限，已取消。
- 最终 Viewer 表单完整显示“选填；留空不验证服务器身份”。

证据：`.tmp/login-vdisplay-20261128/android-home.png`、`android-five.png/xml`、`android-six.png`、`android-viewer-final.png/xml`。2026-11-29 最终修复包及两条实际控制链路见下节，最终 APK SHA-256 为 `941d81156f1340d0ce7f9305a04ca22c5499c85e7a7e768b9eaa62a8a08fd518`。

### Linux

Debian 13 QEMU guest，仓库 `/home/lab/work/dafeiyu-current`。先补齐此前缺失的 `clippy` 与 `rustfmt` 组件。

```text
cargo test --locked --config profile.test.package.argon2.opt-level=3 -p dfy-transport -p dfy-android -p dfy-vdisplay
DFY_XVFB_EXISTING_DISPLAY=:99 cargo test --locked --config profile.test.package.argon2.opt-level=3 -p dfy-vdisplay --test xvfb_integration -- --ignored --nocapture --test-threads=1
```

- 定向测试：8 个测试/文档组，74 passed、0 failed、2 ignored；日志 `.tmp/login-vdisplay-20261128/linux-targeted-tests.txt`，SHA-256 `53284f0175374e9cbc9ddba7cb42f196b6ca0368e975c74fff7e198de9f34690`。
- 强化后的两项 Xvfb 集成测试：2 passed、0 failed；日志 `.tmp/login-vdisplay-20261128/linux-coexistence.txt`，SHA-256 `e0a656b28e3474cb2bac2f9fb9313e79a95f08f9ef8709b7af02145614cf62c8`。共存测试显式使用一次性既有端点 `:99`，验证新端点与既有端点不同、采集画面隔离、输入只作用于新端点、缩放/销毁不改变既有端点，以及父进程 `DISPLAY` 不变。
- 测试构建使用 `profile.test.package.argon2.opt-level=3` 规避 QEMU/TCG 下 Argon2id 导致的既有 10 秒握手超时；生产 KDF 参数未修改。第一次未优化的测试运行确实在该 Android 握手测试上失败，不能隐去。
- Linux `cargo fmt` 此前因组件缺失无法执行；本轮补齐后检查结果见下节最终记录。

### macOS

Windows 交叉检查：

```text
cargo check --locked -p dfy-input --all-targets --target aarch64-apple-darwin
cargo check --locked -p dfy-input --all-targets --target x86_64-apple-darwin
```

均退出 0。成功日志留存于 `.tmp/login-vdisplay-20261128/macos-input-cross-check.txt`，SHA-256 `e44b5ffd6ea4a8cc8550b48145eff20bf16392f468494c1ce9ff16fe2d325df7`。完整 `dfy-cli` macOS 交叉检查未完成：宿主缺少 `ring` 构建所需的 C 编译器 `cc`，失败停在依赖构建，不是已定位的源码错误；失败日志 `.tmp/login-vdisplay-20261128/macos-cli-cross-check-blocked.txt`，SHA-256 `5d37ca66dd062a74565a410fba0b0b411e64179fa639781974ad69a81a7ee59e`。

## 三端续验（2026-11-29）

本轮不是只检查“已连接”，而是逐端确认认证、可见解码画面和目标操作系统实际执行输入。环境为 Windows 11 物理主机、Debian 13 QEMU guest、API36/Android 16 x86_64 模拟器 `emulator-5562`（SwiftShader）；macOS 仍只有前述交叉检查，未参与本轮三端桌面链路。

### 最终构件与命令形态

- Windows `target/debug/dfy.exe` SHA-256：`e035b12e6639737d8162caa1e4f6d1e60bbe464ead75aed916368e8109b54299`。
- Linux Debug `dfy` SHA-256：`e5ade31f646bd5c9579cbd772944851661af3b687ac7a0254244f71a6663d803`。
- 最终 Android Debug APK SHA-256：`941d81156f1340d0ce7f9305a04ca22c5499c85e7a7e768b9eaa62a8a08fd518`，版本 `0.2.2`/versionCode 5。
- 最终 Android 构建命令 `./gradlew :app:testDebugUnitTest :app:lintDebug :app:assembleDebug --offline`：9 suites、37 tests、0 failures/errors/skipped，lint 0 errors/19 warnings，`BUILD SUCCESSFUL`。
- CLI 使用 `dfy agent --host <HOST> --port <PORT> --password-stdin --allow-input ...` 与 `dfy view --addr <ADDR> --password-stdin --expect-fingerprint <HEX> --ui --control --codec <h264|mjpeg> --seconds <N>`；测试口令只经 stdin，不写进证据文档。Windows→Android 的 Viewer 运行在模拟器原生 Android UI，Linux→Windows 与 Android→Windows 的 Viewer 使用桌面 `--ui --control`。
- Windows→Android 最终 Agent 监听 UDP/QUIC `0.0.0.0:25545`；Linux→Windows 使用 SSH 端口转发到 Linux Agent `0.0.0.0:24800`，Windows Viewer 连接 `127.0.0.1:24800`；Android→Windows 使用下述测试桥，Viewer 连接 UDP `127.0.0.1:24445`。

### Windows 物理主机被控 → Android 模拟器查看

最终会话 `38ea766b91319b2aa82b0e1a021d3912`，Agent SPKI `dd0f3325da79d84830527527d1e741d124c0c8d41890d0bea7873bccf633371b`。WGC 选择 `\\.\DISPLAY1 1920x1080`，最终关闭时 Agent 记录 618 帧、2,302,042 字节、RTT 1.632 ms、原因 `ctrl_closed`，输入注入 9 条、忽略 0、失败 0。

为避免把真实桌面或学生信息拍进验收图，Windows 前台运行仅含固定文本的 `LiveProbe.exe`。Android Viewer 截图中可见 `REMOTE_INPUT_OK a b c`；目标 Windows 的 LiveProbe 独立记录 `mouse=(957,467)`、`clicks=1`、`keys=3`。Android UI XML 同时记录接收 2,437 包、616 帧、616 组帧完成/提交、11 关键帧、解析/丢弃/输入拒绝均 0、输入事件 9、RTT 1 ms。截图、目标端事件日志和 Agent 日志三者相互印证，不以 Android 的输入计数代替 Windows 实际执行结果。

证据位于 `.tmp/three-endpoint-live-20261129/windows-android/`：

- `agent-final-apk.log`，SHA-256 `6e13fd797d747a0d621495ad3ca4a3cdb8eea0d3f8eae1132c1607d04177d5db`。
- `probe-final-apk-events.log`，SHA-256 `b244f013bf725c71474d521c8c3cbc3b909874eb7228a6d4ea42daf2f2ca62ab`。
- `viewer-touchfix-final.png`，SHA-256 `6bd7c01fba079c10a63a4855bd9b80041aa8990e58bb927c4c45cb1082a24b1b`；`viewer-touchfix-detail.xml`，SHA-256 `ab66cff645d292e9a60c43800874928b7a570f140424324a3ac96f3dfc94d860`。
- `android-touch-move-build.log`，SHA-256 `b97c78e15d1fdea1e3db96479df133507f9dbc94db7ece9745b263bc4a76c119`。

### Debian 13 QEMU 被控 → Windows 物理主机查看

最终 Agent 日志是 `agent-24800.log`，不是更早的 display 481/端口 25546 记录。Agent 创建隔离 Xvfb id 482、采集端点 `:582`，明确记录物理显示器不变；会话 `57c8b87012ecd7c6c37e5f0ca19f4f90`，SPKI `57182993c76cafdd3f81efe217aae398d592aee4083a490eb8b9768a5c0e42bf`。

Windows Viewer 获得权限位图 `0x00000003`，最终统计 8,805 DATAGRAM、689 重组帧、689 解码帧、689 关键帧、解析失败 0、RTT 5.952 ms。独立 `xev` 实际收到多次 `MotionNotify`、Button 1 按下/释放以及 `a/b/c` 按下/释放；截图可见 `LINUX_HOST_OK` 和 `LINUX_INPUT_OK`。Viewer 请求 600 秒，关闭原因是 `ctrl_error`，不能把这次运行描述为正常完成或长稳通过。

Linux 首次重建曾因根分区 100% 满而 linker bus error；`linux-build-retry.txt` 记录 `/dev/vda1 20G 18G 1.1G 95% /` 后重新构建，`Finished dev profile in 52.91s`。临时增量缓存移到 `/tmp`，未删除仓库或用户文件。

证据位于 `.tmp/three-endpoint-live-20261129/linux-windows/`：

- `agent-24800.log`，SHA-256 `99913749c4b733066ce607d16610ba4f41504d56450e0e6eef5f7b22418f20da`。
- `desktop-viewer.log`，SHA-256 `7338318851c611e41ec71717a115530cfdebd53e1cd9a6fd5a9204d6c2b80dcf`。
- `xev-events.log`，SHA-256 `dfcf74dab8c420272a715c74804ff303e068c156e1b72a9562ce9d377f42ee4f`。
- `viewer-linux-host-ok.png`，SHA-256 `cd039d5a2c20eb0d1df1dbd88bf51c4bc26b7ec06b42f8cabc9dacd1072049f7`。
- `linux-build-retry.txt`，SHA-256 `8381c55fa13bcb6d9e12f85f6f460e862f9bae8af09323afe79c4d6766e4c0a2`。

### Android 模拟器被控 → Windows 物理主机查看

先在 Android 16 系统 MediaProjection 对话框明确选择“Share entire screen”，而不是默认“Share one app”；再通过系统无障碍设置启用大肥鱼远程的“允许发送已支持的手势”，确认服务绑定。最终 Host 握手权限位图 `0x00000083`、9 项能力，初始质量 1080×1920/30fps/4000kbps，首帧 1088×1920 BGRA。150 秒会话统计 1,238 DATAGRAM、248 重组帧、248 解码帧、19 关键帧、解析失败 0、RTT 2.545 ms、原因 `duration`。

Windows Viewer 中远端点击实际进入 `Network & internet`，Android 源端独立截图显示同一页面，前台为 `com.android.settings/.SubSettings`；之后发送真实 HID Home（`0x4a`），前台回到 `NexusLauncherActivity`。早期发送字母 `h` 不离开设置页，那只是普通字符，不是 Home 键，不能计为 Home 验收。

QEMU `hostfwd` UDP 规则未由独立探针证实；`adb reverse` 也不能转发 QUIC/UDP。因此最终会话使用仅存在于 `.tmp` 的测试桥：Android 内 Rust Host 监听 TCP `24444`，转发到 guest UDP `127.0.0.1:24443`；`adb -s emulator-5562 forward tcp:24444 tcp:24444` 把 Windows 侧 TCP 暴露给模拟器；Windows Python 桥连接该 TCP，同时绑定 UDP `127.0.0.1:24445`，以长度前缀双向搬运 QUIC datagram。桌面 Viewer 连接 `24445`。桥为单次连接，每次 Viewer 前必须重新启动；这条链路证明 Android/Windows 应用与 QUIC 业务可用，不证明产品原生模拟器 UDP 直连或公网可用。

最终指针修复会话证据位于 `.tmp/three-endpoint-live-20261129/android-windows/`：

- `viewer-pointer-ui.log`，SHA-256 `d1281813bd84ee3b0509b22400f55d175cee8aae287c7e9ef454f22aee967928`。
- `viewer-pointer-first.bgra`，SHA-256 `e296b06034dab639a784995ab3d81737624e6d81ebd1529eb2a36b95a739260b`。
- `android-pointer-network.png`，SHA-256 `a259bf82700eea6c4575793a594e53a7b5431fa27560c92f44c132ede93c69d5`。
- `android-pointer-build.log`，SHA-256 `7ed4f4c9965f1678b145c76cdda6a9875514141f0cf9dfc0edba34bb9d73b159`；`udp-bridge-pointer.log` 记录 `Windows test UDP/TCP bridge connected`。

最终 Host 输入计数未可靠留存，因此不填写推断值。保留的修复前失败快照是 411 帧、4,054 包、`input_events=61`、`rejected_input_events=0`，但无可见输入动作；这正是“计数成功不等于验收”的反例。

### 本轮复现并修复的四个缺陷

1. **Windows 延迟采集显示器漂移/编码尺寸错配**：原 Agent 在采集线程创建前只保留下标，日志出现“需要 21265920 字节（stride=7680, 2940x1846），实得 8294400”，累计 `captured=103, encoded=0, frames_yielded=0, encode_errors=103`。修复为延迟创建时按稳定监视器设备名重新选择，并用 capturer 实际尺寸设置编码器几何。
2. **Windows 软件 MFT 静止桌面无首帧**：复现为 `captured=1, encoded=1, frames_yielded=0`。MFT lookahead 在静态桌面得不到后续帧，修复为首帧无输出时一次性 drain/flush；不是盲目重试或忽略空解码。
3. **Android Host 按钮包覆盖指针坐标**：`InputWire.kt` 原把 kind `2`（mouse button）也视为坐标包，导致无障碍手势使用按钮包中的旧坐标。修复后只有 kind `3`（move）与 kind `5`（touch）更新最后指针位置。修复前副本 `android-windows/InputWire.kt.before-pointer-fix`，SHA-256 `568ec1670f3a76db97dfb89cd15fba4711cbf8d698e203e43facbac9bd94773d`；修复后源码 SHA-256 `e017bbee7683d3d92181141751e98aaecc83661cca108859909602f700a01dcf`。
4. **Android Viewer 点击前不移动 Windows 指针**：`TouchGesture.begin()` 原只发 button-down，Windows `SendInput` 按钮注入不会移动光标，所以点击落在旧位置。修复为先发 `Input.Move` 再发 `Input.Button`，并更新回归测试。修复前 `windows-android/ViewerHelpers.kt.before-touch-move-fix`，SHA-256 `6c4289c478e4b001870374955cf800dc45b66d5eec72ce48271c7a6fe9944b7b`；修复后源码 SHA-256 `5156e95e5e1a14c5dce3e3f7ea20d3ad96b8d3020df3a9224fd009b95eb42f72`。

另有一次 Android→Windows 初始会话为 299 重组/0 解码；当时 Host 捕获的是锁屏黑画面，不能仅凭解码通过就验收。最终会话已显示 Settings 并达到 248/248 解码。还观察到一次来源黑屏，重启后恢复，根因未确定，不宣称已定位。Android 截图在最终 APK 安装后也曾全黑而 UI XML/像素日志有效，重启应用后恢复；安全固定画面截图已重新人工检查，未发布含真实桌面的 `viewer-firstframe.png` 或 `viewer-touchfix-connected.png`。

### 修复后的最终回归

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --workspace --all-targets --locked
cargo test --workspace --locked
cargo test --locked -p dfy-audio --features device-backend
cargo run --locked -p dfy-cli -- selftest
MSYS=winsymlinks:nativestrict python packaging/tests/smoke.py
python packaging/generate_sbom.py --check --output-sbom target/sbom.cdx.json
python docs/requirements/split-and-verify.py --check
git diff --check
```

全部退出 0：50 个测试/文档组，596 passed、0 failed、8 ignored；audio 12 passed；selftest 60 视频帧/120 DATAGRAM、RTT 0.44 ms；host-runnable packaging checks 全通过；SBOM 审计 18 workspace crates/598 dependencies；需求台账 825 行、0 missing/duplicate、byte-exact concatenation。回归日志 `.tmp/login-vdisplay-20261128/windows-final-three-endpoint-validation.txt`，SHA-256 `9ceadf481fd502a22f010e03b3b9c897a3287fb0b614294c2f578feeca7e512c`；extras 日志 `.tmp/login-vdisplay-20261128/windows-final-ci-extras.txt`，SHA-256 `9f7a521b0bf37e84dce00381172ecdf22d8980d9f897ec631ac3f879d96503c1`。

## 明确边界

- Windows/macOS 本轮完成的是“所选物理显示器输入坐标绑定”，不是 IddCx/macOS 独立虚拟屏实现或真机多屏验收。
- Linux 隔离 Xvfb 不是 Wayland/DRM 扩展显示器；Windows IddCx 仍未接入 DXGI，macOS 仍无受支持的公开虚拟屏 API。当前 `xev` 结果不是复杂 GUI 焦点/IME/多屏或物理桌面验收。
- Android 模拟器不等于物理设备；MediaProjection 与无障碍手势已在模拟器实际授权，但真机键鼠、产品原生 UDP 直连和弱网未验收。Debug APK 不是签名发布包。
- 三端结果来自 Windows 物理主机、Debian QEMU 与 Android 模拟器；Android→Windows 含 `.tmp` UDP↔TCP 测试桥。QEMU UDP 转发未由独立探针证实，不能外推为两台物理设备、公网或 Relay 验收。
- Linux Viewer 600 秒以 `ctrl_error` 结束，Android 黑屏根因未定；没有长稳、并发或持续 120fps/弱网结论。
- loopback、QEMU、模拟器和交叉编译不能写成物理真机、公网或完整 Release 验收。
- 留空 Android pin 降低服务器身份固定强度；本轮只把选择和安全提示做清楚，没有增加 TOFU、持久设备信任、撤销或登录限流。
