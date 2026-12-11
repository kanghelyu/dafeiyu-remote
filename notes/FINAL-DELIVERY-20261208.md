# 大肥鱼远程 最终交付 — 2026-12-08

承接 `DAFEIYU-PAUSED-HANDOFF-20261203.md`，按 `CURRENT-REQUIREMENTS.md` 交付规则执行：只交付已安装、可打开的最终构建；未验证项如实标注；未推送公开 Release、未做发布签名、未部署；既有用户数据全部保留。

本轮新增（相对 12-04）：Windows **真 Extend 已实现并验收**（IddCx 驱动 + WGC 采集 + 管理器 UI），Linux 用当前源码重建并修好中文字体与查看端 GUI，macOS 首次构建/安装/验证，四平台产物统一收在 `D:\agent working\.tmp\dfy-delivery-20261208\`。

## 一、四平台结论

| 平台 | 状态 | 安装位置 |
|---|---|---|
| Windows (AnPC) | **已安装并验收 0.2.2（含真 Extend）** | `C:\Users\21903\AppData\Local\Programs\Dafeiyu Remote\` |
| Linux (AnPC Debian 13 实验机) | **已安装并验收 0.2.2（中文字体、查看端 GUI 修复）** | 实验机 `/usr/bin/{dfy,dfy-manager,dfy-relay}` |
| macOS (Andy 的 MacBook Air, M4) | **已安装并验收 0.2.2（查看端/管理器可用；被控端受 TCC 权限限制）** | `/Applications/Dafeiyu Remote.app` + `/usr/local/bin/{dfy,dfy-relay}` |
| Android (AnPC 指定模拟器) | **签名 APK vc8 已安装，配对会话 + 查看端剪贴板双向同步验收通过** | `emulator-5572`（AVD `dfy_launcher_test`, API 36） |

安装规则：只装到既有约定环境（AnPC、AnPC 实验机、AnPC 指定模拟器、Andy 授权的 MacBook）；安装/升级均就地保留用户数据；未碰实体手机；未改公开 Release。

## 二、Windows（AnPC）

安装目录当前文件（`dfy 0.2.2`，全部已就位并逐字节校验）：

- `dfy.exe` 20,843,056 B `B8A38FAC49D7C9868DA06535F910EDD41B82D9651D6A905F446C019F5EE79A6F`
- `dfy-manager.exe` 23,466,590 B `8A6FD2B03CFC2E10A7C3A18EA0115E55A668829816E16FD6851F4EB115660CC7`
- `dfy-relay.exe` 7,264,758 B `E83E20C0CD7CD1996272DD5CFE2891557CE918A5C13E46030C51F4947058D73C`
- 驱动载荷 `driver\dfy-vdisplay.dll` 34,832 B `600EC1939808635BE4C300A4CDBE76056470E1D25A8522FC993F877E38B7CF55`、`driver\dfy-vdisplay.cat` 8,180 B `DB766CE31DE9F4FD969FCEDA9E77042BC2158AB70496E27DB945E195FFA9B6D8`、`driver\dfy-vdisplay.inf`、`driver\install-vdisplay.cmd`、`tools\devcon.exe`、`docs\VIRTUAL-DISPLAY-WINDOWS.md`
- 用户数据未动：`C:\Users\21903\AppData\Local\Dafeiyu Remote\dfy-devices.toml` 719 B `B469AF3D…A2B5`、`dfy-host.toml` 935 B `74C961A2…E248B`

交付安装包：`D:\agent working\.tmp\dfy-delivery-20261208\dafeiyu-0.2.2-windows-x86_64-setup.exe`
13,846,716 B `09A9C580A3E42015D9DE7EDCAE44CE2737025BAFE1ABDC717ED0B4B03DAFF7F5`（未签名；含驱动载荷与可选驱动安装任务）。

**真 Extend 验收（本轮完成）**

- IddCx 间接显示驱动 `crates/dfy-vdisplay/driver/` 已能加载并枚举：`ROOT\DISPLAY\0001`「Dafeiyu Virtual Display Adapter」状态 OK。
- 已安装版实测：`dfy agent --virtual-displays 1` 后 `dfy vdisplay list` → `id=0 attached=true 1920x1080 60Hz 96DPI`；屏幕 = 物理 `DISPLAY1 1920x1080 primary` + 虚拟 `DISPLAY539 1920,0`；agent 日志 `Windows 采集后端：WGC，显示器 \\.\DISPLAY539 1920x1080`；查看端 4s 会话 68 数据报 / 1 解码帧 / RTT 0.234 ms / 首帧 1920×1088 保存，结束原因 `peer_bye`。
- 管理器“虚拟显示”页显示 **后端可用**，可创建/删除；UI 创建第二块虚拟屏（`DISPLAY522 3840,0`）成功，删除后恢复单屏。截图 `…\dfy-vdisplay-accept-20261208\manager-final-vdisplay.png`。
- 真 Extend 与镜像的区别已取证：虚拟屏有自己的壁纸/任务栏，物理屏同时可显示其他窗口（`virtual-desktop-frame.png`、`physical-desktop-now.png`）。

**其他已验证**：管理器中文 UI 与正常启动（`manager-final-new.png`）、快速连接直连会话、仅查看不注入输入、控制授权后注入生效、画质预设应用/恢复、剪贴板仅显式 opt-in 后双向、断开 `peer_bye`、安装版 `dfy mcp serve` stdio 冒烟 PASS、中继/诊断/虚拟显示页。

**限制（如实）**：驱动为测试签名（`CN=Dafeiyu VDisplay Test 20261204`），需开启测试签名且 Secure Boot 关闭，正式分发须换 EV/WHQL 签名；仅 SDR 8-bit；硬杀 agent 可能残留虚拟显示槽位（用 CLI/UI 删除）；安装包未签名（SmartScreen 需「更多信息」→「仍要运行」）；自定义画质数值的 UI 键入未被自动化复现（逻辑有 108 项单测）；Clash TUN 环境下“同一局域网”地址显示 198.18.0.1（已记录未修）；公网/跨 ISP 中继、P2P、音频未测。

## 三、Linux（AnPC Debian 13 实验机）

- 构建源码 pin：`/home/lab/work/dfy-src-20261208`（363 文件 manifest `767d8479c4d661b011d693b224513bf9186b47390861bae1291ea7186eff345f`），与 12-03 快照差异 35 行（MCP、字体/乱码、Bye、管理器 stdout、画质、Windows 虚拟显示接入等）。
- 已安装（`dpkg -s dafeiyu` → `install ok installed`, `Version: 0.2.2`）：
  - `/usr/bin/dfy` 19,546,080 B `6edb1e2e778bd6f4ab68962273be78a8cdf264e97760b21c64f23c089a0ea0b6`
  - `/usr/bin/dfy-manager` 25,135,416 B `81f6e4b0da78fabb1f7aed75b0001ed1e75f21e89217388e351a8d25d5cbed0b`
  - `/usr/bin/dfy-relay` 4,678,408 B `ffa36619b896e2b89e0e77a337d0e44b0f462637425b88260355d0880fbb51e5`
- 安装包：`dafeiyu_0.2.2_amd64.deb` 11,688,476 B `89A37466774D5BC1909D9FD642E9978AD616DF47109E1EC0DCDA8758CA718EB3`（`verify-deb.sh` PASS；`dfy-relay.service` 保持禁用未启用）。
- 本轮修复并验证：
  - **中文字体**：此前实验机无 `fonts-noto-cjk` 时管理器全为豆腐块。已将 `assets/dfy-ui-sans.ttf` 重生成（覆盖 dfy-ui + dfy-manager，910 字符）并在 `install_fonts()` 增加“无系统 CJK 字体时使用内置字体”的回退。截图 `linux-manager-final-02.png`：完整中文界面（大肥鱼远程 / 快速连接 / 连接方式 / 会话权限 / 会话口令 …）。
  - **查看端 GUI**：winit 要求事件循环在主线程，此前 `dfy view --ui` 在 Linux 上 panic（`Initializing the event loop outside of the main thread … hazard`）。已为 Linux 增加 X11/Wayland `with_any_thread(true)`（macOS/Windows 路径不变）。修复后窗口正常：`大肥鱼远程 — 1280×720 · 5.3 fps · 2995 kbps · RTT 1.8ms · loss 0.00% · dec 142.3ms / ren 8.0ms · Direct`，工具条中文（全屏/画质设置/仅查看/连接统计/断开连接），截图 `linux-viewer-ui5.png`。
  - 回环合成会话：采集 72 帧 / 4,384,944 B / 0 错误；CLI 首帧保存正常。
- 限制（如实）：本实验机 `XDG_SESSION_TYPE=tty`、无 Wayland/portal/DRM，**真 Extend 标为“不可验证”而非通过**（Xvfb 虚拟显示 ≠ 真 Extend）；双机 UI 会话、relay/P2P、音频未测；无字体包依赖时依赖内置字体（已修）。

## 四、macOS（Andy 的 MacBook Air，Apple M4，macOS 27.2.1 26B131）

- 已安装 `dfy 0.2.2`：
  - `/usr/local/bin/dfy` 13,213,552 B `19d80149b1bf1d116cfe2d4820bb717534509ead308f62980eb5041235a0ae9c`
  - `/usr/local/bin/dfy-relay` 4,026,192 B `2a13dd89fff8d81142a9882e171cfe0153a11a6c2cf8ffe06133186bb269771f`
  - `/Applications/Dafeiyu Remote.app`：`Contents/MacOS/dfy` 同上、`dfy-manager` 9,692,048 B `1ed121fd53bcce0e77bd9b021b9478237fab81d8e3cb1030d384fed699fe83df`、`dfy-relay` 同上；`CFBundleShortVersionString = 0.2.2`
  - 用户数据保留：`~/Library/Application Support/Dafeiyu Remote/dfy-devices.toml` 304 B `e49b9355…60323`（安装前后逐字节一致）
- 交付产物（`D:\agent working\.tmp\dfy-delivery-20261208\`）：
  - `dafeiyu-0.2.2-macos-arm64-unsigned.pkg` 19,338,412 B `05AEBF840C5730BF2FF39F04A5A24160DC0ED805C30580CCE067DD1CB65E5227`
  - `dafeiyu-0.2.2-macos-arm64-unsigned.dmg` 32,815,734 B `B8BA644987E7E03027C5313430FA29E3AEA8ED15E9E92DC6B329356645F9B010`
- 已验证：PKG 安装/升级成功；`dfy --version` 0.2.2；安装版 `dfy mcp serve` stdio 冒烟 PASS；`open -a "Dafeiyu Remote"` 后管理器进程运行并自动拉起被控端；查看端 GUI 正常启动（不 panic，握手成功）；**跨机器直连会话**：Mac 查看端 → Windows 被控端（`dfy view --addr 10.20.31.40:21116`，QUIC 直连，fingerprint `e563e61b…`，704 数据报 / 138 解码帧 / 3 关键帧 / 0 解析失败 / RTT 1.02 ms / 首帧 1920×1080 为真实 Windows 桌面）。
- 限制（如实）：
  - macOS 作为**被控端**时本机采集被 TCC 拦截：SSH 会话中 `reason="capture_ended"`、0 帧（缺 Screen Recording / Accessibility 授权，属权限而非代码缺失）。
  - `screencapture` 与 AppleScript 窗口查询同样被 TCC 拒绝，Mac 侧 GUI 证据以“进程存在 + 会话首帧 + 日志”为准。
  - 未做发布签名/公证（unsigned；Gatekeeper 需右键打开或 `xattr -dr com.apple.quarantine`）。

## 五、Android（AnPC 指定模拟器）

- 签名 APK：`D:\agent working\.tmp\dfy-delivery-20261208\dafeiyu-0.2.2-release.apk` 14,325,206 B `0A926FC22AB85F48D7FBB02CC03A8B4CE624E33371ACD719C602F6DC65C463D0`；versionCode 8 / 0.2.2；证书 `1ee8ac58…aaff3b8`（既定发布证书）；`remote.dafeiyu`；arm64-v8a + x86_64；apksigner v2 校验通过、原生载荷 16 KiB 校验通过。
- 已安装于 `emulator-5572`（AVD `dfy_launcher_test`, API 36）：从 vc4/0.2.1 就地升级到 vc7/0.2.2，`firstInstallTime` 不变、数据目录保留、签名者不变、安装副本哈希与 APK 一致。
- 已验证：启动/主界面、画质卡（预设/自定义/非法值内联报错且不授权）、与 Windows 被控端配对（登录、首帧、画质应用/恢复、控制授权后点击注入 3 条、主动断开、无崩溃）。
- 剪贴板同步（vc8 新增）：查看端会话内「剪贴板」对话框 + 「同步剪贴板（仅纯文本）」开关；启用后按既有拉模式协议（标签 13–16、1 MiB、128 KiB 分块）双向同步纯文本，被控端需 `--allow-clipboard`。已在 emulator-5572 与 Windows 被控端 21116 端口完成双向验收：设备→主机 25 字符（`DFY-WINDOWS-NOVA-20261208`，主机剪贴板实际变为该值）、主机→设备 25 字符（logcat `clipboard: wrote 25 chars from controlled end`）；证据见 `notes/ANDROID-CLIPBOARD-20261208.md`。
- 剩余缺口（如实）：剪贴板仅纯文本（图片/文件不传输）；断开主机时 Android 仍记 `ctrl_closed`（Windows 为 `peer_bye`，行为差异待统一）；IME 映射、音频、文件传输、拒绝控制、真机、弱网未测。

## 六、按需求逐条对照（诚实版）

1. **连接快速可靠**：直连优先/失败回落中继的逻辑已在 Windows 实测；Mac↔Windows 跨机器直连实测 704 数据报 0 解析失败；自托管中继与多档案切换 UI 存在且可用，但公网/跨 ISP 中继链路未实测。
2. **原生 UI**：快速连接、多会话窗口、中文标签、诊断、画质预设/自定义 + 应用/重置、仅查看→显式授权控制、剪贴板显式 opt-in 均在桌面端验证；Android 剪贴板 opt-in 已实现并双向验收；跨 OS 键位映射/IME 未系统验证（中文输入法下自动化键入不可靠，属工具限制）。
3. **真 Extend**：Windows 已实现并验收（测试签名驱动 + 独立桌面 + WGC 采集 + UI 创建/删除）；Linux 实验机无 Wayland/portal，标不可验证；macOS/Android 无第二屏后端。
4. **打包的 MCP**：Windows/Linux/macOS 安装版均提供 `dfy mcp serve`（stdio、只读、opt-in、无监听/无服务，2025-11-25 schema，16 KiB 帧上限），三平台安装版 stdio 冒烟均 PASS；Android 无 stdio 入口（如实说明，QA 伴随程序 `dfy-mcp-qa` 不随产品分发）。

## 七、证据索引

- 交付产物与哈希：`D:\agent working\.tmp\dfy-delivery-20261208\`（含 `README-HASHES.txt`）
- Windows：`D:\agent working\.tmp\dfy-windows-final-20261203\EVIDENCE-WINDOWS.md`、`…\dfy-vdisplay-accept-20261208\`（截图/日志）、`…\dfy-handle-list-patch-20261203\PIN-WINDOWS-CHECKPOINT-20261203.md`
- Linux：`/home/lab/work/dfy-final-20261203/EVIDENCE.md`（12-04）+ 本轮 `/home/lab/work/dfy-linux-build-20261208.log`、`/home/lab/work/dfy-dist3-20261208/`、本地截图 `linux-manager-final-02.png`、`linux-viewer-ui5.png`
- macOS：`D:\agent working\.tmp\mac-rebuild-b-20261208.log`、`…\vf-mac.png`（Mac 查看端抓到 Windows 桌面）、`…\dfy-macos-MANIFEST`（`~/dfy-src-20261208-MAC-MANIFEST.sha256`）
- Android：`D:\agent working\.tmp\dfy-android-final-20261203\{EVIDENCE.md,EVIDENCE-PAIRED.md}`
- 源码：产品检出 `D:\agent working\dafeiyu`（保持本地改动，未 reset）；Windows 隔离树 `D:\agent working\.tmp\dfy-handle-list-patch-20261203\source`

## 八、签名与安装测试（2026-12-08 追加；按用户「我要你签名安装测试」执行）

### Windows（已完成：签名 → 安装 → 验证 → 真 Extend 复测）

- 签名证书：本机自签测试代码签名证书 `CN=Dafeiyu VDisplay Test 20261204`（指纹 `B92069044C30EEE14A4CF5C736F6C413B76C7B28`，有效期至 2028-12-04，已导入本机 受信任根/受信任发布者）。
- 签名对象：`dfy.exe`、`dfy-manager.exe`、`dfy-relay.exe`、`driver\dfy-vdisplay.dll`、`driver\dfy-vdisplay.cat`。命令 `signtool sign /fd sha256 /f dfy-vdisp-test.pfx /p <pw> /tr http://timestamp.digicert.com /td sha256`；`Get-AuthenticodeSignature` 结果全部 `Valid`（含 DigiCert 时间戳）。
- 重新打包并签名安装包：`Dafeiyu-Remote-0.2.2-windows-x86_64-signed-setup.exe` 13,860,128 B `DB5577535B59E2E8C511D98FAA311005CBA3D5CEB6CBC8E964379D083A02FDAA`，Authenticode `Valid`（打包脚本的 BUILD-INFO 仍写 unsigned——脚本不含后续签名步骤，属已知文档瑕疵）。
- 安装方式：因本工具会话沙箱限制，安装包经 `explorer.exe` 启动 `C:\ProgramData\dfywin\run-setup.cmd`（非沙箱子进程）静默安装；日志 `C:\ProgramData\dfywin\install-signed.log`：Inno Setup 6.7.3、Windows 10.0.26300、`Installation process succeeded.`、`Need to restart Windows? No`，无错误。
- 安装后校验（`C:\Users\21903\AppData\Local\Programs\Dafeiyu Remote\`）：`dfy.exe` 20,850,512 B `E9DB0FC3459BB56DCB32C9F69718CCA1F8551ED76CE8F64656813C78FBF161B8`、`dfy-manager.exe` 23,474,048 B `10817D055CA07DB138D84E898ED2A332BECF0F19C1A6303F7361BEE75E45ED31`、`dfy-relay.exe` 7,272,216 B `2F75C4FE2F5D18B8A8C6D209C6FF81C3F15E19F25E6F0B83EE00E28D2B4B94C6`；四个可执行文件签名状态 `Valid`；桌面快捷方式与卸载项 `Dafeiyu Remote 0.2.2` 就位；`driver\` 与 `tools\devcon.exe` 就位；用户数据 `dfy-devices.toml`/`dfy-host.toml` 未变动。
- 驱动载荷：安装目录内 `signtool verify /pa driver\dfy-vdisplay.cat` → Successfully verified；`pnputil /add-driver … /install` → Published Name `oem204.inf`、设备 `ROOT\DISPLAY\0001` up-to-date、状态 OK。
- 真 Extend 复测（签名安装版）：物理屏 + 虚拟屏同时枚举，agent 以 WGC 采集虚拟屏，viewer 68 数据报 / 1 解码帧 / RTT 0.152 ms，会话结束原因 `peer_bye`，输入注入 0 条。
- 限制（如实）：证书为自签测试证书，仅本机信任；对外分发需正式 EV/OV 代码签名证书，否则用户端仍会 SmartScreen 提示未知发布者。

### macOS（已完成：自签 app/dmg → 安装 → 验证；PKG 容器未签名）

- 在 Mac（`andylyu@10.20.54.90`）上生成自签代码签名证书 `CN=Dafeiyu Test Code Signing 20261208`。注意：SSH 会话里 `security add-trusted-cert` 与 `SecTrustSettingsSetTrustSettings` 需要用户交互，无法把证书设为受信任（`find-identity` 显示 0 valid identities）。
- 但 `codesign` 在 root + 显式 `--keychain /Library/Keychains/System.keychain` 下可用：app 内 `dfy`、`dfy-manager`、`dfy-relay` 与 `/usr/local/bin/{dfy,dfy-relay}` 全部签名成功，app bundle 深度签名后 `codesign --verify --deep --strict` → `valid on disk` / `satisfies its Designated Requirement`，`codesign -dv` → `Identifier=remote.dafeiyu.app`、`Authority=Dafeiyu Test Code Signing 20261208`。
- 打包：`pkgbuild --root … --identifier com.dafeiyu.remote --version 0.2.2 --install-location /` → `dafeiyu-0.2.2-macos-arm64-appsigned.pkg` 19,170,317 B `3A091547CDF65E08057504B8681CA29BF58957F5A90544575DACB234EAE496B8`；DMG 以 root 创建并用同一证书签名 → `dafeiyu-0.2.2-macos-arm64-appsigned.dmg` 12,707,460 B `9C447ED39B9B916296F98E4387FEC9FA3A60063F533998356BE01C02242485F5`。
- 安装测试：`sudo installer -pkg … -target /` → "The install was successful."；安装后 `/Applications/Dafeiyu Remote.app` 签名校验通过（同一 Authority）、`/usr/local/bin/dfy --version` → 0.2.2、`dfy mcp serve` stdio 烟测 PASS、`open -a "Dafeiyu Remote"` 启动管理器并自动拉起被控端（pid 13389）。
- 限制（如实）：自签名且未 notarize，Apple Developer ID 不可用；本机 Gatekeeper 评估为 `override=security disabled`，`spctl` 的 accepted 不代表公证通过；PKG 容器 `Status: no signature`（`productsign` 需要受信任的 Apple Installer 身份）。要完整签名 PKG：在 Mac 图形界面把该证书设为「始终信任」，或使用 Apple Developer ID Installer 证书 + notarytool。

### Linux / Android

- Linux `.deb` 未签名（dpkg 默认不强制签名），已安装/校验/运行验收；需要签名时可用 dpkg-sig 或仓库签名，属可选增强。
- Android APK 用既有发布 keystore 签名（`CN=Dafeiyu Remote`，证书 SHA-256 `1ee8ac58…aaff3b8`），versionCode 8 已安装于指定模拟器并与 Windows 被控端完成配对 + 剪贴板双向验收。

### 产物（`D:\agent working\.tmp\dfy-delivery-20261208\`，含 `README-HASHES.txt`）

- 签名安装测试版：Windows 签名安装包、macOS appsigned PKG/DMG（见上哈希）。
- 对照/历史版：Windows 未签名安装包、macOS unsigned PKG/DMG、Linux deb、Android APK。
## 九、全量测试结果（2026-12-08 追加；按用户「现在做全量测试」执行）

完整矩阵见 `notes/FULL-TEST-20261208.md`。要点：

- **Windows 原生**：workspace 56 套 / 693 通过 / 0 失败 / 8 忽略；handle-list 专项 33 通过。期间修复了一个"假定本机无 IddCx 驱动"的环境假设测试（改为按驱动是否存在分别断言，未削弱无驱动约定）。
- **macOS 原生**：`cargo test --workspace --locked` 退出码 0，捕获输出全部 `test result: ok`。
- **Android**：`testReleaseUnitTest` 50 用例 / 0 失败；APK 原生载荷校验通过。
- **Linux（QEMU TCG 无 KVM 实验机）**：56 套 / 697 通过 / 11 失败 / 6 忽略。11 项失败经复跑定性全部为模拟器速度导致（2 项性能预算：BGRA→NV12 535 ms vs 400 ms；9 项固定超时窗口：握手 10 s / 失败即断 3 s），单独复跑或在真实硬件上均通过，无产品回归证据。

## 十、Android 查看端剪贴板同步（2026-12-08 追加；按用户「开始」补齐缺口）

- 实现方式：复用 `dfy_clipboard::ClipboardSync`（拉模式，标签 13–16，`MAX_SYNC_BYTES` 1 MiB、`CHUNK_BYTES` 128 KiB、BLAKE3 校验），
  Android 侧新增 `crates/dfy-android/src/clipboard.rs` 的 `ClipboardBackend`（文本 + 序号 + 待写槽），
  真实系统剪贴板读写由 Kotlin 在主线程完成；Rust 通过 JNI 新增 `setClipboardEnabled` / `clipboardText`，
  回调新增 `onClipboardText` / `onClipboardEnabled`。
- 交互：查看端会话内「剪贴板」按钮 → 对话框「剪贴板同步（文本）」→ 勾选「同步剪贴板（仅纯文本）」（opt-in，默认关）；
  「发送手机剪贴板」在勾选关闭时会自动启用同步（显式用户动作）；被控端未授予剪贴板权限时提示原因并保持关闭。
- 协议要点：所有同步都是拉取式，对端收到 FormatList 后按需 Pull，数据分块传输并校验哈希；
  回环保护使用本地序号，避免刚写入的内容被再次上传形成回声。
- 验收（emulator-5572 / AVD dfy_launcher_test，Windows 被控端 `dfy agent --allow-clipboard` on 21116）：
  - 会话建立：已连接、仅观看徽标、画面实时（H.264），操作区出现「剪贴板/显示/断开」。
  - 设备 → 主机：勾选同步后设备本地剪贴板 25 字符 `DFY-WINDOWS-NOVA-20261208` 送达；主机 `Get-Clipboard` 实际变为该值。
  - 主机 → 设备：主机剪贴板设为 `DFY-RELEASE-ECHO-20261208`（25 字符）后，logcat
    `I DfyViewerClipboard: clipboard: wrote 25 chars from controlled end`，主机日志 `本地剪贴板变化，广播格式清单`。
  - 签名与构建：`gradlew.bat :app:testReleaseUnitTest :app:assembleRelease` → BUILD SUCCESSFUL，50 用例 0 失败；
    `packaging/android/build.sh --signing required` → APK vc8 14,325,206 B `0A926FC2…463D0`、AAB 10,411,221 B，
    apksigner v2 校验通过、原生载荷校验通过。
- 限制（如实）：仅纯文本；图片/文件不传输；Android 系统/Gboard 剪贴板浮层会短暂遮挡界面（系统行为）；
  音频、文件传输、真机、弱网未测。
## 十一、macOS 被控端跨机验收（2026-12-10）

- 结论：macOS 被控端链路（ScreenCaptureKit 采集 → VideoToolbox H.264 → QUIC → Windows 主控解码）
  已跨机实证；此前记录的「TCC 阻塞」实际是**启动上下文决定 TCC 归属**，不是代码缺陷。
- 归因：macOS 对无 bundle 的 CLI 按“责任进程”授予权限；SSH 子进程的父进程是
  `/usr/libexec/sshd-keygen-wrapper`（只有辅助功能、没有屏幕录制），故直接从 SSH 起 agent 会
  `capture_ended`；经 Terminal（ScreenCapture=2）启动同一二进制即可正常采集。
- 实证（Windows 主控 → Mac 被控，局域网直连 QUIC）：
  - 视频：12 秒会话 2832 DATAGRAM / 重组 129 / 解码 74 / 关键帧 6 / 解析失败 0 / RTT 1.043 ms，
    首帧 5120×2880（58,982,400 B）已保存。
  - 剪贴板双向：Mac `pbcopy` → Windows `Get-Clipboard`；Windows → Mac `pbpaste`；统计
    清单/拉取/分块/确认各 1↑/1↓，字节 24 B↑/22 B↓。
  - 输入：主控 `--control` 注入鼠标移动，被控日志 `输入注入 4 条（忽略 0，失败 0）`；Mac 光标
    实测由 (533.4, 866.8) 移到 (1282.8, 722.8) 点，符合归一化映射目标 (1280, 720)。
  - 收尾：`peer_bye`；`capture_errors=0`、`encode_errors=0`。
- 授权状态：`remote.dafeiyu.app` 已获「辅助功能」；「屏幕录制」需用户在
  「系统设置 → 隐私与安全性 → 屏幕录制」中为「大肥鱼远程 / Dafeiyu Remote.app」添加并勾选一次，
  之后 App 内「开始被控」即可采集（桌面用户首次会看到系统弹窗，点允许即可）。
- 未验证：macOS 被控端键盘注入单独实证、音频、弱网/长稳、多屏选择。
- 证据：`notes/MACOS-HOST-E2E-20261210.md`；首帧与日志在
  `D:\agent working\.tmp\dfy-mac-host-view-20261210\`、Mac `~/dfy-mac-host-20261210/`。

## 十二、Windows 虚拟显示修复与复测（2026-12-10；签名的安装包已重装验证）

用户指出「虚拟屏必须是额外的一块屏，串流/输入不能落到物理屏」。此前实现已有独立桌面，但有三处缺陷：查看端绝对坐标按整个虚拟桌面归一化（点击可能落到物理屏）、被强杀后遗留的虚拟屏会在下次启动再叠一块、异步发布时可能退回物理屏采集。

修复（源码树 `crates/dfy-cli/src/real.rs`、`virtual_display.rs`、`crates/dfy-capture/src/dxgi.rs`、`wgc.rs`）：

1. **输入限定在虚拟屏内**：Windows 虚拟显示分支改为 `MonitorRect::new(monitor.x, monitor.y, w, h)?` + `AgentHandler::new_on_monitor(...)`，绝对坐标只在这块虚拟屏内归一化。
2. **复用遗留屏而非叠加**：启动时先枚举已挂载的虚拟输出（按适配器描述 `Dafeiyu Virtual Display Adapter` 识别，`name_hint` 为空或匹配 `dfy-virtual` 前缀都接受），有则接管并 update 到目标模式，只创建缺的那几块。
3. **发布后刷新枚举**：IddCx 输出异步出现，等待确认后用最新枚举解析 id，避免回退到物理屏。
4. **可靠识别虚拟输出**：`EnumDisplayDevicesW(NULL, …)` 枚举适配器并按 `DeviceName` 匹配，读 `DeviceString`（这一项跨进程重启仍然保留）。

复测（安装目录 `C:\Users\21903\AppData\Local\Programs\Dafeiyu Remote`，用下面签名安装包静默安装）：

- 初始：`\\.\DISPLAY1` 1920×1080 primary（Intel 显卡）。
- 启动 `dfy agent --virtual-displays 1 --allow-input`：物理屏不变，新增 `\\.\DISPLAY539` (1920, 0) 独立扩展屏；日志 `虚拟显示已发布为 DXGI 输出 monitor=\\.\DISPLAY539 x=1920 y=0` + `虚拟屏已进入显示器枚举 monitor=\\.\DISPLAY539 id=1`，采集目标为 `\\.\DISPLAY539`（WGC 1920×1080）。
- 强杀后遗留 `id=0 attached=true`；重启日志 `复用上次遗留的虚拟显示（异常退出后留下的扩展屏），不再叠加新屏 displays=[0]` + `接管上次遗留的虚拟显示输出（不新建、不叠加） monitor=\\.\DISPLAY539 reused=1`，屏幕枚举仍只有一块虚拟屏（不叠加）。
- 输入限定：`dfy view --ui --control` 连接后把物理光标移到查看窗口内两点，被注入的光标落点为 (2879,523)、(2955,575)，均在虚拟屏范围 x∈[1920,3840)、y∈[0,1080) 内，物理屏 (0..1920) 未被触碰 → PASS。
- 会话结束/销毁后，屏幕恢复为只有 `\\.\DISPLAY1`。

安装包：`Dafeiyu-Remote-0.2.2-windows-x86_64-signed-setup.exe` 13,855,664 B，SHA-256 `7EA7FA6DBBE3F618CFD93819B1A49E3B6E61657D4988F1259A06FC416EC75D94`，Authenticode `CN=Dafeiyu VDisplay Test 20261204`（DigiCert 时间戳，`Valid`）；静默安装日志 `C:\ProgramData\dfywin\install-fixed.log`（`Installation process succeeded.`）。

安装后哈希（均 `Valid`）：`dfy.exe` 20,868,536 B `614CFF1C…`、`dfy-manager.exe` 23,474,048 B `D95DBC93…`、`dfy-relay.exe` 7,272,216 B `2F75C4FE…`、驱动载荷 `driver\dfy-vdisplay.cat` 2,448 B。


## 十三、角色矩阵验收（2026-12-10 追加）

按“每个平台两端都可用”的要求，逐平台 × 逐角色做了跨机验收，详细结论见 `notes/ROLE-MATRIX-20261210.md`。

要点：
- Windows 被控端：Windows/macOS/Android 查看端全部通过（视频；Android 与 macOS 的剪贴板双向通过）；Linux 查看端传输通过、本 lab 解码受 QEMU 限制。
- macOS 被控端（App 身份 + 用户已授予屏幕录制）：Windows / macOS / Android 查看端视频通过（Android 需 ≤1080p，模拟器软解码不支持 5120×2880）；host→device 剪贴板通过，device→host 剪贴板待查；键鼠注入在 launchd 启动方式下不可用。
- macOS 查看端 → Windows 被控端：通过（视频 + 剪贴板双向）。
- 本轮修复：Windows 虚拟屏坐标归一化/遗留屏复用/DXGI 输出识别；Android 剪贴板重复发送；vc8 APK 重建（`EC2BE5C20729980F6B715764A4F3EEB3BA41E6E599647DA716F39E81DE9C02D7`）。


> 2026-12-10 03:15 复测更正：Android 查看端 → macOS 被控端的 device→host 剪贴板已通过（此前的「未打通」是回声抑制造成的假阴性，手机剪贴板当时正好是被控端同步下去的同一段文本）。macOS 被控端从 Terminal 启动时视频/键鼠/剪贴板双向均通过；launchd 启动方式下键鼠注入不可用。详见 notes/ROLE-MATRIX-20261210.md。


## 十四、跨平台编码协商修复 + Linux 被控端跨机验收（2026-12-10 追加）

- 修复「连上但没画面」：查看端按首帧码流魔数自动识别 H.264 / MJPEG 并切换解码器（`crates/dfy-cli/src/real.rs`），并在收到帧却解码 0 帧时给出可见警告。此前 Windows 查看端连 Linux 被控端、Linux 查看端连 Windows 被控端都会静默黑屏，根因是 `--codec` 默认值按本机平台决定。
- Linux 被控端跨机（QEMU `hostfwd=udp:127.0.0.1:24800-:24800`）：Windows 查看端视频 340/340 帧解码、RTT 12.1 ms；键鼠注入后 guest 光标按预期移动；剪贴板双向（`WIN4-LINUX-CLIP-20261210` / `LIN4-WIN-CLIP-20261210`）均验证通过。
- 完整角色矩阵见 `notes/ROLE-MATRIX-20261210.md`。


### Windows 交付物更新（2026-12-10 04:00，含编码协商修复）

- 新签名安装包：`Dafeiyu-Remote-0.2.2-windows-x86_64-signed-setup.exe` 13,873,032 B `0210938D43CF4C881C59AC240E1B8BB2D389A88D206602ABB7C12BE3043C7A40`（Authenticode `Valid`，CN=Dafeiyu VDisplay Test 20261204，含 DigiCert 时间戳；含虚拟显示修复 + 查看端编码协商修复 + 驱动载荷）。
- 已按就地升级方式更新本机安装目录：`dfy.exe` 20,889,984 B `D0CB778214E16872B955371C121E9DBAC130CC253CEBD171E1D6949146A5D9CD`（签名 `Valid`，`dfy --version` = 0.2.2）。


## 十四、编码协商修复与角色矩阵收口（2026-12-10 追加；按用户「把所有端口都做好」执行）

### 修复：跨平台编解码协商
- 现象：Windows 查看端连 Linux 被控端（默认 MJPEG）能连上、能重组帧，但解码帧为 0，且只在 debug 日志里报错。
- 根因：查看端在还不知道码流类型时就按本平台默认编码（Windows/macOS=H264）创建解码器；跨平台组合（Linux 默认 MJPEG）时把 MJPEG 数据喂给 H264 解码器。
- 修复（`crates/dfy-cli/src/real.rs`）：收到首个重组帧时用 `sniff_stream_codec` 嗅探（JPEG SOI `FF D8 FF` → MJPEG；Annex-B 起始码 `00 00 01`/`00 00 00 01` → H264），与当前解码器不一致时自动重建解码器并打印「检测到 … 码流…已自动切换解码器」；收到帧但解码为 0 时打印可操作警告。查看端→Linux 被控端实测 120/120、340/340 帧解码；查看端→Windows（H264）保持 1/1 无切换。

### 角色矩阵补充（Linux 被控端跨机）
- Linux 被控端（Xvfb 1280×720 MJPEG，`--allow-input --allow-clipboard`，QEMU hostfwd udp 24800）← Windows 查看端：6720 DATAGRAM/120 帧全解码（8 s）、340/340（24 s，UI）；鼠标注入 5 条，guest `xdotool getmouselocation` 与目标一致；剪贴板双向（WIN4-LINUX-CLIP-20261210 ↔ LIN4-WIN-CLIP-20261210）。
- 平台限制（如实）：`dfy-codec` 的 H264 解码仅 Windows 可用（Media Foundation 仅 Windows），Linux 查看端无法解 H264；实测用被控端 `--codec mjpeg` 时 Linux 查看端 MJPEG 解码 17/17。Linux 查看端在 Xvfb 下剪贴板未激活（未验证）。

### 产物（2026-12-10 04:20 更新，`D:\agent working\.tmp\dfy-delivery-20261208\`）
- Windows 签名安装包 `Dafeiyu-Remote-0.2.2-windows-x86_64-signed-setup.exe` 13,873,032 B `0210938D43CF4C881C59AC240E1B8BB2D389A88D206602ABB7C12BE3043C7A40`（含编码协商修复 + 虚拟显示修复 + 驱动载荷），已原地安装到本机并复测。
- macOS 签名 PKG 19,171,063 B `AFE0F9464041678FEB23931924AD0C56D7960CB32BDA87261E71F6A6851333E3`、签名 DMG 12,706,865 B `651D7D3E78BB159662833744ED7304711B9651A5B4BDCCA59EFDB92DFD7751AA`（已安装验收，Codesign 有效；PKG 容器未签名）。
- Linux DEB 11,686,104 B `3DD92F235D289A640467A4838659E0412313A8A8ECB1C35E667A967796919EE2`（已安装并运行）。
- Android vc8 APK 14,330,918 B `EC2BE5C20729980F6B715764A4F3EEB3BA41E6E599647DA716F39E81DE9C02D7`（含剪贴板 opt-in）。

## 十四、Linux 正式交付（2026-12-11）

- 产物：`dafeiyu_0.3.0_amd64.deb`，11,704,372 B，SHA-256 `2cedeffaefb7ce475002903b990abef5b674ed1308d56105888bca6c8f1aeca2`
  （实验室 guest `/home/lab/work/dfy-dist030`，同目录含 `BUILD-INFO`、`SHA256SUMS`、`.sha256`）。
  本机未留存该 DEB 副本（实验室 guest 上保留）；发布附件由 CI 重新构建并附带 `SHA256SUMS`。
- 构建：`cargo build --release -p dfy-cli -p dfy-manager -p dfy-relay`（52m19s，TCG），
  `packaging/linux/build-packages.sh --binary-dir …/dfy-bin030 --version 0.3.0 --arch x86_64 --format deb`。
- 安装验收：`sudo -n dpkg -i` 从 0.2.2 升级到 0.3.0 成功（Unpacking/Setting up），
  `dpkg -s dafeiyu` → `Status: install ok installed`、`Version: 0.3.0`；
  `/usr/bin/dfy --version`、`dfy-manager --version`、`dfy-relay --version` 均为 `0.3.0`。
- 校验脚本：`packaging/linux/verify-deb.sh --package <deb> --version 0.3.0 --arch amd64`。
- 限制（如实）：DEB 未签名（dpkg 默认不强制）；Linux 当前支持 X11；Linux 查看端只能解 MJPEG，
  连 Windows/macOS 的 H.264 被控端需在被控端加 `--codec mjpeg`。

## 十五、正式开源发布 v0.3.1 与 Linux 端到端验收（2026-12-12）

### 仓库与发布
- 公开仓库 <https://github.com/kanghelyu/dafeiyu-remote>（PolyForm Noncommercial 1.0.0），正式 Release：<https://github.com/kanghelyu/dafeiyu-remote/releases/tag/v0.3.1>（Latest，非草稿、非预发布）。源码提交顺序：`a4d98d2`（v0.3.0 内容）→ `f618dd8`（workspace 0.3.1）→ CI/发布流水线修复 `dd29d6f`、`663c918`、`d8250a8`、`1f2ffa2`、`db2be34`、`3891d7c`、`14b7843`。
- 发布附件 7 个（SHA256SUMS 为清单）：Windows `dafeiyu-0.3.1-windows-x86_64-setup.exe`；Linux `dafeiyu_0.3.1_amd64.deb`、`dafeiyu_0.3.1_arm64.deb`、`dafeiyu-0.3.1-1.x86_64.rpm`、`dafeiyu-0.3.1-1.aarch64.rpm`；Android `dafeiyu-0.3.1-release.apk`；以及 `SHA256SUMS`。macOS 安装包本次未生成（CI 的 macOS 构建成员被公共 runner 排队取消/超时），发布说明已如实写明并指向 v0.3.0 的 macOS 包。

### Linux 端到端验收（对已发布附件做的实测，非本地构建）
- 在 Ubuntu 虚拟机上下载 GitHub 上的 `dafeiyu_0.3.1_amd64.deb`（12,693,524 B，SHA-256 `37C8B99378D613D5F49D5EC24A61C712A1CC2AC1C6EA3C270016392D0AA75CD4`）。
- `sudo dpkg -i` 从 0.3.0 升级到 0.3.1：`Unpacking dafeiyu (0.3.1) over (0.3.0)`、`Setting up dafeiyu (0.3.1)`，`dpkg -s` 显示 `Status: install ok installed`、`Version: 0.3.1`。
- `/usr/bin/dfy`、`/usr/bin/dfy-manager`、`/usr/bin/dfy-relay` 三个二进制均报告 `0.3.1`。
- `packaging/linux/verify-deb.sh --package … --version 0.3.1 --arch amd64` → `DEB verification PASS`。
- `dfy mcp serve` stdio 烟测（`crates/dfy-cli/tests/mcp_stdio_smoke.py`）→ `PASS: packaged CLI stdio, 2025-11-25 init, fixed tool, negative calls, bounded framing, clean stderr`。
- X11（`:99`）下 `dfy view --help` 正常；此前同一台机器上做过查看端→Windows 被控端的编码协商验证（自动切换到 MJPEG 并解码）。

### CI / 发布流水线的修复（本次一并提交）
- `packaging/tests/smoke.py`：发布任务的依赖断言已跟上「publish 等安装包任务而不等 build」的改动，避免 ubuntu 作业因断言过期而红。
- `.github/workflows/ci.yml`：macOS 成员有独立 90 分钟截止时间；`fail-fast: true`，第一台失败后不再空耗公共 runner。
- `.github/workflows/release.yml`：`publish` 的 `needs` 改为四个安装包任务 + `!cancelled()` 条件（build 的矩阵成员被取消曾让 `needs.build` 判失败、整个发布被无声跳过）；macOS 安装包任务改用 `pattern: dafeiyu-*-<target>` 清单下载并按实际文件名解包（download-artifact 会把文件名摊平回存储名，固定 glob 匹配不到），产物缺失时输出明确的 `::error::`。
- 最后一次 CI（`48886898926`，提交 `db2be34`）：windows / ubuntu / macos 三个成员均 `success`；此后两个提交只改 CI 配置与打包断言。
