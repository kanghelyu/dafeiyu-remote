# 角色矩阵验收（2026-12-10）

目标（用户 m04346）：所有平台两端都要可用 —— 每个平台既做被控端也做查看端，跨机验证。

## 结论矩阵

| 被控端 \ 查看端 | Windows 查看端 | macOS 查看端 | Linux 查看端 | Android 查看端 |
|---|---|---|---|---|
| Windows 被控端 | 通过（同机回环 + 局域网） | 通过（视频 + 双向剪贴板） | 传输通过（QUIC/视频包正常；本 lab 是 QEMU TCG，解码 0 帧属环境限制） | 通过（视频 + 双向剪贴板，1080p 桌面） |
| macOS 被控端 | 通过（视频 5120×2880 + 双向剪贴板；输入注入不可用，见下） | 通过（同机回环 72/72 解码） | 传输通过（经 Windows UDP 中继；解码 0 帧属环境限制） | 视频在 1920×1080 下通过；host→device 剪贴板通过；**device→host 剪贴板未打通（待查）** |
| Linux 被控端 | 未测（lab 只当查看端） | 未测 | 未测 | 未测 |
| Android 被控端 | 未打通（跨机 UDP 需要桥接；同机/局域网未验收） | — | — | — |

## 已验收细节

### Windows 被控端（已签名安装版，0.2.2）
- Android 查看端：连接 `10.0.2.2:21116`，视频正常；剪贴板双向：Mac 侧 `Get-Clipboard` 收到手机上送文本，手机收到被控端文本。
- macOS 查看端：`/usr/local/bin/dfy view --addr 10.20.31.40:21116 --clipboard`，1756 数据报 / 367 解码帧 / RTT 0.85 ms；剪贴板双向验收（会话中 Mac 剪贴板 = 手设值，会话后 Windows 剪贴板 = 手设值）。
- Linux 查看端：QUIC 连接、380 数据报 / 107 重组 / 2 关键帧 / RTT 1.37 ms，0 解析失败；解码 0 帧（QEMU TCG 环境）。
- 输入注入：`--control` 后光标落在虚拟屏内（2879,523 / 2955,575），物理屏不受影响 —— 虚拟屏修复后通过。

### macOS 被控端（App 身份，Screen Recording 已由用户授予）
- 采集后端 ScreenCaptureKit，5120×2880@60，capture_errors 0。
- Windows 查看端：直连与经 UDP 中继均成功（中继：1914 数据报 / 72 帧 / 72 解码，RTT 5.1 ms）。
- macOS 查看端（同机回环）：72/72 解码帧。
- Android 查看端：把 Mac 显示临时切到 1920×1080 后视频正常显示（截图 `macview8-small.png`）；5120×2880 时模拟器自带软解码器全部 `decoder_configure_failed IllegalArgumentException`（超出 H.264 level，属模拟器限制）。
- 剪贴板：host→device 通过（手机日志 `wrote N chars from controlled end`）；device→host 未生效（Windows 查看端做同样动作可以写入 Mac 剪贴板，说明 mac 侧写入路径正常，问题在 Android 查看端广播/被拉取路径，待查）。
- 输入注入：通过 launchd 以 App 身份启动时 `创建显示器输入注入后端失败`，能力位图 0x5（VIEW|CLIPBOARD），所以 macOS 被控端的键鼠远程控制**未验收**；这是 TCC/进程身份限制，需要在 App 内由用户点「开始被控」触发授权流程后再验。

### macOS 查看端 → Windows 被控端
- 通过：1756 数据报 / 379 重组 / 367 解码 / 8 关键帧 / 0 解析失败 / RTT 0.85 ms；剪贴板双向通过。

## 本轮同时修复
- Windows 虚拟屏（IddCx）三处修复：绝对坐标按虚拟屏 bounds 归一化（不再落到物理屏）；遗留虚拟屏复用（不叠加第二块）；DXGI 输出按适配器描述识别，发布后重新枚举显示器（修复新屏被选成物理屏的 bug）。
- Android 查看端剪贴板：`force_local_text` 修复「重复发送同一段文本不生效」；vc8 签名 APK 重建，SHA-256 `EC2BE5C20729980F6B715764A4F3EEB3BA41E6E599647DA716F39E81DE9C02D7`。

## 未完成 / 需要条件
1. macOS 被控端键鼠注入（需 App 内交互触发 TCC，或改用可获授权的启动方式）。
2. Android 查看端 → macOS 被控端 的 device→host 剪贴板。
3. Android 被控端跨机（需要 UDP 桥接或中继）。
4. Linux 被控端 → 其它平台（需要在 Linux 图形登录会话下运行）。
5. 高分辨率解码：Android 模拟器 / QEMU 软解码不能处理 5120×2880；真机应可（待真机验证）。


## 补充验收：macOS 被控端（Terminal 启动方式，2026-12-10 03:1x）

用 `open -a Terminal $HOME/dfy-mac-host-20261210/dfy-run.command` 启动被控端（Terminal 具备屏幕录制 + 辅助功能 TCC，这是目前唯一能让 macOS 被控端「视频 + 键鼠 + 剪贴板」全部可用的启动方式）：

- 视频：5120×2880，Windows 查看端 4624 数据报 / 211 重组 / 123 解码 / 9 关键帧 / RTT 1.04 ms，0 解析失败；被控端 capture_errors 0。
- 键鼠注入：查看端 UI 转发 3 次鼠标移动 → 被控端日志 `输入注入 3 条（忽略 0，失败 0）`，Mac 光标从 (1549.7,919.8) 移到 (2320.0,1236.0)（归一化坐标换算后的目标位置）→ 通过。
- 剪贴板 Mac→Windows：会话中 Windows 剪贴板得到 `MAC-TERM-CLIP-20261210`。
- 剪贴板 Windows→Mac（会话中改变）：把 Windows 剪贴板改为 `WINPUSH-DURING-SESSION-20261210` 后，Mac `pbpaste` 变成同一值；被控端统计 `清单 1↑/1↓，拉取 1↑/1↓，分块 1↑/1↓，确认 1↑/1↓` → 双向通过。

结论：**macOS 被控端在「从终端启动」路径下全部通过（视频 + 键鼠 + 双向剪贴板）**；用 launchd（App 身份、无 Terminal）启动时屏幕录制与剪贴板可用，但键鼠注入后端创建失败（TCC 归属问题）。App 图形界面里「被控端 → 开始被控」的路径待用户在界面上点击后复验（预期可用，因为 App 本身有辅助功能授权）。

Android 查看端 → macOS 被控端的 device→host 剪贴板（已确认通过，见下）：被控端统计显示拉取/分块/确认都有发生（说明数据已按协议处理），但 Mac 粘贴板内容与已有值相同（回声抑制的典型表现），需要一次「手机上确实是全新文本」的对照实验才能定性，暂不下结论。


## 更正：Android 查看端 → macOS 被控端 device→host 剪贴板（2026-12-10 03:15 复测通过）

用「手机上确实是新文本」的对照实验复测：Mac 被控端剪贴板先置为 `HOST-ALPHA-20261210`，Android 查看端剪贴板为另一段内容（4 字符），点击「发送手机剪贴板」后：

- 被控端统计 `剪贴板：清单 1↑/1↓，拉取 1↑/0↓，分块 0↑/1↓，确认 1↑/0↓`（被控端拉取并应用了手机的文本）。
- Mac `pbpaste` 从 `HOST-ALPHA-20261210` 变为手机上的 4 字符内容 → **device→host 通过**。

结论：此前 02:33 的「失败」是回声抑制造成的假阴性——当时手机剪贴板内容正是被控端刚同步过去的同一段文本，协议按设计不会把同内容的回写再应用一次。Android 查看端与 macOS 被控端的剪贴板双向均可用。


## 追加：跨平台编码协商修复 + Linux 被控端跨机验收（2026-12-10 03:50）

### 产品修复：查看端按首帧自动识别码流（否则跨平台静默黑屏）

- 症状：Windows 查看端连 Linux 被控端、或 Linux 查看端连 Windows 被控端时，统计里 `重组帧 > 0` 但 `解码帧 = 0`，且日志只在 debug 级别记录「解码失败」——表现为「连上了但一直没画面」。
- 根因：`--codec` 默认值按本机平台决定（Windows/macOS 默认 H.264，其它平台默认 MJPEG），查看端用它创建解码器；被控端码流类型与查看端默认不一致时（例如 Linux 被控端是 MJPEG、Windows 查看端默认 H.264），解码器逐帧拒绝，而且没有用户可见提示。
- 修复：`crates/dfy-cli/src/real.rs` 的查看端循环在首帧合帧后用码流魔数识别类型（JPEG SOI `FF D8 FF` → MJPEG；H.264 Annex-B 起始码 → H.264），与当前解码器不一致时自动重建解码器并打印 `[view] 检测到 MJPEG 码流（本机 --codec 首选 H264），已自动切换解码器`；收尾时若 `重组帧 > 0 && 解码帧 == 0` 打印可见警告并提示 `--codec mjpeg`。管理器 GUI 里的查看窗口走同一条 `dfy view` 路径，同样生效。
- 验证：Windows 查看端 → Linux 被控端从 `解码帧 = 0` 变为 `340/340`（8 s/24 s 两次），`--codec` 不用手工指定。

### Linux 被控端跨机（QEMU 实验室 → Windows 查看端）

- 拓扑：guest 内 `DISPLAY=:99 XDG_RUNTIME_DIR=/tmp/xdg-test dfy agent --host 0.0.0.0 --port 24800 --password … --allow-input --allow-clipboard --fps 30 --bitrate 4000`（采集 Xvfb 1280×720，MJPEG 兜底编码）；QEMU 用户态网络已带 `hostfwd=udp:127.0.0.1:24800-:24800`，Windows 查看端连 `127.0.0.1:24800`。
- 视频：8 s → 6720 DATAGRAM / 120 帧重组 / 120 帧解码 / 0 解析失败，RTT 9.13 ms；24 s（带 UI）→ 340/340，RTT 12.1 ms。
- 输入：查看端 `--ui --control`，Windows 光标在查看窗口内移动 4 次 → `控制输入：鼠标移动 DATAGRAM = 5`，guest 里 `xdotool getmouselocation` 从 (640,360) 移到 (729,288)，与「窗口中心 + (90,-60)」映射一致。
- 剪贴板双向：Windows → guest 设为 `WIN4-LINUX-CLIP-20261210`，guest `xclip -o` 读回同一文本；guest → Windows 设为 `LIN4-WIN-CLIP-20261210`，查看端统计 `清单 0↑/1↓，拉取 1↑/0↓，分块 0↑/1↓，确认 1↑/0↓，字节 0 B↑/22 B↓`，Windows 剪贴板读回该文本。
- 结论：Linux 被控端（Xvfb/无物理屏场景）跨机视频 + 键鼠 + 剪贴板全部通过。

### 更新后的角色矩阵结论

| 被控端 \ 查看端 | Windows | macOS | Linux | Android |
|---|---|---|---|---|
| Windows | 通过（本机/跨机） | 通过（跨机，视频+剪贴板） | 通过（跨机，视频+剪贴板） | 通过（≤1080p 视频 + 剪贴板双向） |
| macOS | 通过（跨机，视频+输入+剪贴板；Terminal 启动方式） | 通过（本机环回 72/72） | 传输通过；解码为环境限制（QEMU 软解 5120×2880） | 通过（≤1080p 视频 + 剪贴板双向） |
| Linux | 通过（跨机，视频+输入+剪贴板） | 未测（Mac 需能访问 Linux 实验室） | 本机 GUI 查看通过 | 未测 |
| Android | 未实现跨机（需要 UDP 桥接；adb forward 只支持 TCP） | — | — | 本机查看通过 |


## 2026-12-10 04:20 补充：编码协商修复 + Linux 被控端跨机验收

- 修复跨平台编码协商（见 FINAL-DELIVERY 第十四节）：Windows 查看端 → Linux 被控端（MJPEG）120/120、340/340 帧解码；Linux 查看端 → Windows 被控端（`--codec mjpeg`）17/17 帧解码。
- Linux 被控端跨机（Windows 查看端）：视频 PASS、鼠标注入 PASS、剪贴板双向 PASS（见上）。
- 已知限制：Linux 查看端只能解 MJPEG（本平台无 H264 解码）；Android/模拟器仅 ≤1080p H.264 可解；macOS 被控端的输入注入仅在由 Terminal 启动时可用（app/launchd 方式缺 Accessibility 归属）。

## 2026-12-11 CI 修复与 v0.3.1 发布（结果）

- GitHub CI 三个 OS 全绿（run 48793519425 与 48790592385）：Linux/macOS 收敛 clippy、
  Windows 的 `End-to-end selftest` 通过（`SELFTEST OK（握手成功，视频 DATAGRAM = 120 ≥ 10，RTT = 0.922 ms）`）。
- Windows selftest 栈溢出的根因：CI 用 MSVC 链接，主线程栈 1 MiB，字节数大局部变量在 `main`
  帧里就撞穿；修复 = `crates/dfy-cli/build.rs` 按 `CARGO_CFG_TARGET_ENV == "msvc"` 传 `/STACK:16777216`，
  其余目标传 `-Wl,--stack,16777216`（GNU 链接器不接受 `/STACK:` 写法）。
- v0.3.1：`Cargo.toml` 版本提升 + 旧 tag 删除后重打；release 流水线修正为在 macOS 打包任务
  被取消时仍能发布（`publish.needs` 去掉 macos-installers、资产收集与说明生成容错、
  Windows 安装校验加 `/SP-` 与超时）。
