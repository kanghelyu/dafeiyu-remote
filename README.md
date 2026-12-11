# 大肥鱼远程 / Dafeiyu Remote

> 一个完全自研、跨平台（Windows / macOS / Linux / Android）的远程桌面与设备协作工具。
> 低延迟串流、P2P 直连、键鼠/剪贴板/文件互通，协议与核心实现独立。

**状态：v0.2.2 开发中。** 当前版本聚焦简化连接、设备保存、后台被控端与平台生命周期；仍有明确的真机、跨物理机、公网、长稳、MSRV 与安装发布验收缺口，不能作为发行说明。

## 为什么做它

现有远控产品要么闭源、要么四端体验割裂；我们希望有一套**协议公开、实现可审计、四端边界一致**的远控基础设施：

- **快**：QUIC + DATAGRAM 承载视频/音频，应用层 FEC，自适应码率，目标 1080p60 / 局域网 4:4:4。
- **直连**：自研 ICE-lite 打洞 + 自有 relay 中继兜底，不依赖第三方信令。
- **安全**：TLS 1.3 + 设备 Ed25519 身份绑定，relay 零知识；默认最小权限。
- **四端角色**：Windows / macOS / Linux 已接主控端与被控端原生代码；Android 已接 Kotlin/JNI 主控端与被控端。macOS 的 TCC 后实屏/输入、Android 真机与独立多屏仍未验收，Wayland 不支持。
- **可扩展**：能力矩阵协商，新老客户端可混连；协议规范独立发布，鼓励第三方实现。

## 架构一览

```
┌──────────── 主控端（原生 UI） ────────────┐        ┌──────────── 被控端（原生 UI/服务） ───────┐
│ 桌面 winit/softbuffer Viewer              │        │ 桌面 Agent / Android Kotlin 前台服务      │
│ Android Viewer                            │        │ 采集(DXGI/WGC/ScreenCaptureKit/X11/投影)  │
│ dfy-session (会话/输入/剪贴板/文件)        │  QUIC  │ 编码(NVENC/AMF/QSV/VideoToolbox/MediaCodec)│
│ dfy-transport (quinn/TLS1.3/DATAGRAM)     │◄──────►│ dfy-input (SendInput/CGEvent/X11/无障碍)   │
└───────────────┬───────────────────────────┘        └───────────────┬─────────────────────────┘
                │ 信令(WSS)/候选交换                               │
        ┌───────▼────────┐                                ┌───────▼────────┐
        │ RDV 信令/ID 服务 │◄──── relay（零知识中继，UDP） ──►│ RDV / relay    │
        └────────────────┘                                └────────────────┘
```

- 协议规范：[`spec/DFYP-v1.md`](spec/DFYP-v1.md)（Apache-2.0 / CC-BY-4.0 发布）
- UI：桌面 Manager 为 `eframe`/`egui`，Viewer 为 `winit`/`softbuffer`；Android 为 Kotlin/JNI。已移除 Flutter 规划，不再描述为四端 UI 方案。

## 目录

| 路径 | 内容 |
|---|---|
| `crates/` | Rust workspace：协议、传输、NAT、采集、编解码、输入、剪贴板、文件、虚拟屏、会话、CLI、安全存储、Host 生命周期、`dfy-manager` 与 `dfy-ui` |
| `android/` | Android Kotlin/JNI 主控端与被控端、MediaProjection 前台服务及设备保存 |
| `spec/` | 自研协议规范（DFYP/1） |
| `design/` | 产品与架构设计文档 |
| `research/` | 逆向/调研笔记（**仅本地保留，不随仓库发布**） |

## 图形化管理面板与简化连接

`dfy-manager` 使用 eframe/egui 原生桌面部件，提供设备、被控端、中继、虚拟显示和诊断五页。设备页可直接填写主机地址与会话口令，也支持粘贴“地址 会话口令”；连接时可选择记住会话口令，之后一键重连。设备支持收藏、重命名、删除，收藏优先并按最近使用排序。

设备元数据持久化；只有选择记住时才将会话口令交给系统安全存储：Windows DPAPI、macOS Keychain、Linux `secret-tool`。档案不保存明文口令；解密或校验失败会回到口令输入。未勾选记住时不保存会话口令。Manager 默认数据根为：

- Windows：`%LOCALAPPDATA%/Dafeiyu Remote`；
- macOS：`~/Library/Application Support/Dafeiyu Remote`；
- Linux：绝对 `XDG_CONFIG_HOME/Dafeiyu Remote`，否则 `~/.config/Dafeiyu Remote`。

旧设备/中继文件以 `create-new` 方式迁移，不覆盖已有目标。旧 `dfy-host.toml` 不自动迁移或重加密，因为 canonical config path 参与 DPAPI account 绑定。

```bash
cargo run -p dfy-manager -- --config ./dfy-relay-profiles.toml --devices ./dfy-devices.toml
# 直达指定页面：devices / agent / relays / displays / diagnostics
cargo run -p dfy-manager -- --config ./dfy-relay-profiles.toml --tab diagnostics
```

Windows 11 已实际检查 Manager 页面渲染，并在隔离配置下验证后台被控端保存/恢复口令、启动与停止；Linux/macOS 新 UI、高 DPI 与真实用户安装路径仍未完整验收。会话口令策略为至少 6 个 Unicode 标量、最多 1024 个 UTF-8 字节、非全空白；生成口令仍为高熵随机值。详见 [E25 记录](notes/connection-background-lifecycle-20261129.md)。

## 后台被控端与登录自启动

Manager 的“被控端”页可在前台运行，也可保存加密 Host 配置后后台运行；Host 操作由后台线程执行，不阻塞 UI。后台进程脱离 Manager，关闭管理端后仍可运行。CLI 提供：

```bash
# 1) 加密保存；会话口令只从 stdin 读取，不出现在命令行
printf '%s\n' "$DFY_HOST_PASSWORD" | dfy host save --config ./dfy-host.toml \
  --host 127.0.0.1 --port 21116 --password-stdin

# 2) 前台运行，或脱离 Manager 后台运行
dfy host run --config ./dfy-host.toml
dfy host start --config ./dfy-host.toml
dfy host status --json --config ./dfy-host.toml
dfy host stop --config ./dfy-host.toml

# 3) 可选：当前用户登录后自启动（不是登录前服务）
dfy host startup enable --config ./dfy-host.toml
dfy host startup status
dfy host startup disable --config ./dfy-host.toml
```

Windows 以每用户计划任务实现登录自启动和异常重启；Linux 使用用户 systemd；macOS 使用 LaunchAgent。均为当前用户、登录后机制，不提供登录前或 Secure Desktop 控制。Windows 隔离验收未修改真实用户启动项/服务；三平台真实登录、注销、异常恢复与权限边界仍待分别验证。

## 平台安全与保活边界

- **Windows 锁屏**：只读检查当前输入桌面，仅 `Default` 可用；非交互桌面暂停采集、拒绝输入并清理按住状态，恢复时请求关键帧。不切换桌面、不注入 Secure Desktop、不绕过 UAC/UIPI；尚无物理锁屏实测。
- **Android 被控端**：可选开机提醒只发通知，不自动恢复采集；`WAKE_LOCK` 与 `mediaProjection` typed foreground service、常驻通知已接入。Android 14+ 使用前台服务类型，Android 15+ 对开机启动 `mediaProjection` 有限制；重启/进程死亡后必须重新授权。无障碍手势不等于安全锁屏控制，真机与厂商保活未验收。
- **Android 设备保存**：设备元数据与 AndroidKeyStore AES-GCM 密文分开保存，最多 64 台设备，支持收藏/重命名/删除/一键重连；备份关闭。解密或校验失败时重新输入会话口令。

## 文件传输（主控端 → Agent）

主控端把本地文件/目录发给 Agent，Agent 落到指定目录；协议见 `design/024-file-transfer.md`，
v1 复用 control 流（256 KiB/块，按 16 MiB 或 64 块回 Ack，BLAKE3 校验，原子落盘 `.dfy-part` → rename）。

```bash
# Agent：开启接收目录（不存在会自动创建）
printf '%s\n' 'example-passphrase-change-me' | cargo run --release -p dfy-cli -- agent --port 21116 --password-stdin --recv-dir ./incoming

# 主控端：发送文件（可多次 --send-file，目录会被展开递归发送）
printf '%s\n' 'example-passphrase-change-me' | cargo run --release -p dfy-cli -- view --addr 127.0.0.1:21116 --password-stdin --seconds 15 \
  --send-file ./report.pdf --send-file ./screenshots/
```

实测（Windows 本机回环，直连）：3 MiB 随机二进制 + 54 B 文本 → `文件：offer 2，块 13（3.00 MiB），确认 2，结果 2，完成 2，失败 0`，
落盘两个文件 SHA-256 与源文件一致。

## 音频（实验性）

```bash
# 被控端：16kHz/单声道/20ms PCM 经音频 DATAGRAM 发送
dfy agent --audio-out
# 主控端：收到后写入默认输出设备
dfy view --addr 127.0.0.1:21116 --audio-in --volume 50 --mute
```

无输入设备的机器可用 `--audio-out --audio-test-tone` 发合成正弦波验收链路；
这**不是**真实麦克风采集。当前已接入 100ms 抖动缓冲、音量与静音，但仍无丢包补偿或回声消除；真实麦克风、设备输出听感与跨机长稳未验收。

## 经中继连接（防火墙友好的兜底路径）

当两端都在 NAT 后面、UDP 打洞不可行时，用一台有公网 IP 的机器做中继。
中继是**零知识**的：它只按 tag 把两个 UDP 端点的包互相转发，不解析 QUIC、不终结 TLS，
因此端到端加密不受影响。

```bash
# 1) 在中继机生成配置并启动（Linux/Windows 均可）
dfy-relay config init --out relay.toml
dfy-relay serve --config relay.toml

# 2) 被控端：指定中继地址、relay_key 与两端共享的随机 tag
printf '%s\n' 'example-passphrase-change-me' | dfy agent --relay relay.example.com:21117 \
  --relay-key 'base64:<relay_key>' --relay-tag '00112233445566778899aabbccddeeff' --password-stdin

# 3) 主控端：同样的中继参数；显式启用剪贴板
printf '%s\n' 'example-passphrase-change-me' | dfy view --relay relay.example.com:21117 \
  --relay-key 'base64:<relay_key>' --relay-tag '00112233445566778899aabbccddeeff' --password-stdin --clipboard
```

`--relay-tag` 在使用 `--relay` 时必填，并不再从会话口令派生。实际部署应使用随机生成的 16 字节 tag；
会话口令至少 6 个 Unicode 标量、UTF-8 不超过 1024 字节且非全空白，推荐用 `--password-stdin` 或交互式隐藏输入，不要使用命令行明文参数。

实测（本机回环中继、6 秒）：视频 DATAGRAM 359、重组帧 60、关键帧 1、解析失败 0、
RTT 0.41 ms；剪贴板 24.55 KiB 分块闭环。设计细节见 `design/022-relay-client.md`。

## P2P 直连（UDP 打洞）

两端都能出 UDP 时优先打洞直连，失败再回退中继。打洞流程：STUN 探测公网映射 →
交换候选 → 双端互发打洞帧 → 把已连通的 socket 交给 QUIC（TLS/会话语义与中继路径完全一致）。

```powershell
# 被控端：固定本端端口 + 对端候选（对端候选也可留空，运行时从 stdin 粘贴）
dfy agent --p2p --peer <对端IP:端口> --p2p-port 21120 --punch-timeout-ms 8000

# 主控端：同样给对端候选
dfy view --p2p --peer <被控IP:21120> --p2p-port 21121 --seconds 10
```

- 有公网 STUN 时用 `--stun stun.example.com:19302` 获取 ServerReflexive 候选（可逗号分隔多个）。
- 注意：候选只枚举本机网卡 IP，**不能用 `127.0.0.1` 当对端**（socket 绑在网卡 IP 上收不到回环包）；
  同机测试请用网卡 IP（例如 `172.18.0.1`）。
- 本机回环实测：`打洞成功：本端 0.0.0.0:21121 ↔ 对端 172.18.0.1:21120` → QUIC 握手成功、RTT 0.548 ms。
  设计细节见 `design/023-p2p-punch.md`。

## 构建与自测

前置：Rust stable。`Cargo.toml` 仍声明 MSRV 1.75，但当前锁定依赖中有 94 个声明更高 Rust 版本，本机只有 rustc/cargo 1.100 且无 1.75 工具链；**MSRV 1.75 尚未验收，当前依赖与该声明不一致**。本阶段 Windows 最终 Rust 回归为 54 个测试/文档组、629 passed、0 failed、8 ignored；Manager 19 项测试、strict Clippy `-D warnings` 与 fmt 通过，日志见 `.tmp/windows-current-20261129/rust-final-validation.log`。

```bash
cargo build --workspace
cargo test --workspace
cargo run -p dfy-cli -- selftest      # 端到端回环自测：QUIC 握手 + 视频/输入 DATAGRAM
```

两个进程手动对跑（协议 demo，无真实采集）：

```bash
cargo run -p dfy-cli -- demo-agent --port 21116 --password-stdin
cargo run -p dfy-cli -- demo-client --addr 127.0.0.1:21116 --password-stdin
```

**真实屏幕串流**（Windows：DXGI 采集 + Media Foundation H.264；其它平台：MJPEG 兜底）：

```bash
# 被控端：采集本机屏幕并推流（Ctrl+C 退出）
cargo run -p dfy-cli -- agent --port 21116 --password-stdin --monitor 0 --fps 30 --bitrate 8000

# 主控端：连接、解码、打印统计，可选把首帧存成裸 BGRA
cargo run -p dfy-cli -- view --addr 127.0.0.1:21116 --password-stdin --seconds 10 --save-first first-frame.bgra

# 再加控制输入与双向剪贴板；Agent 也必须显式启用对应能力
cargo run -p dfy-cli -- agent --port 21116 --password-stdin --allow-input --allow-clipboard
cargo run -p dfy-cli -- view --addr 127.0.0.1:21116 --password-stdin --control --clipboard --seconds 10
```

- `--codec h264|mjpeg` 选择编码格式（两端必须一致）。Windows 默认 `h264`（Media Foundation 硬编优先）；
  其它平台默认 `mjpeg`（纯 Rust，无系统编解码依赖，逐帧关键帧、丢包只损单帧）。
- Linux 被控端（X11 GetImage 采集 + MJPEG）代码已就绪；Linux 原生 X11 输入注入与剪贴板测试已通过，完整跨机远控链路仍未验证。
- `--fps` 支持 1–120；`--bitrate` 是用户上限。连接建立后，接收端每 500ms 发送实际视频流量反馈，Agent 结合 RTT/丢包调整分辨率、帧率和码率；调整失败会回滚编码器。
- 安全默认：Agent 只监听 `127.0.0.1`，输入注入、剪贴板和文件接收均需显式启用；对外监听时必须显式指定 `--host 0.0.0.0`。会话口令没有默认值，至少 6 个 Unicode 标量、UTF-8 不超过 1024 字节且非全空白。

实测（本机 2800×1840 桌面，6 秒）：398 个视频 DATAGRAM / 401 KiB、60 帧重组、24 帧解码、0 解析失败、RTT 0.571 ms；首帧转 PNG 后是真实桌面画面。详见 [design/014-real-pipeline-verified.md](design/014-real-pipeline-verified.md)。

输入与剪贴板链路（本机 8 秒实测）：合成 16 次鼠标移动 → agent 注入 16/16（忽略 0、失败 0），view 侧 `控制输入：鼠标移动 DATAGRAM = 16`；剪贴板文本双向闭环各 1 次（清单 / 拉取 / 分块 / 确认）。当前 Agent 侧需显式 `--allow-input` / `--allow-clipboard`，view 侧用 `--control` / `--clipboard` 开启；会话开始前的本地剪贴板内容不会自动上传。详见 [design/021-clipboard-sync.md](design/021-clipboard-sync.md)、[design/022-relay-client.md](design/022-relay-client.md)。

### Linux 无物理显示器虚拟显示

```bash
# Agent 创建两块隔离 Xvfb，采集第 2 块的 640×480 画面；退出时销毁
printf '%s\n' "$DFY_PASSWORD" | cargo run -p dfy-cli -- agent \
  --port 21116 --password-stdin --codec mjpeg \
  --virtual-displays 2 --virtual-monitor 1 \
  --virtual-width 640 --virtual-height 480 --virtual-refresh 60 \
  --allow-input

# 另一个终端查看/调整/销毁同一用户的受管显示
cargo run -p dfy-cli -- vdisplay list
cargo run -p dfy-cli -- vdisplay update --id 1 --virtual-width 1280 --virtual-height 720
cargo run -p dfy-cli -- vdisplay destroy --id 1
```

Linux 后端为每块显示启动独立 Xvfb，并验证 PID、启动时间和命令行所有权；采集与输入只连接
选中的 `:N` 端点，不改进程的 `DISPLAY`，也不改变物理桌面。Agent 在接收新连接前检查显示
健康；活动采集失败时会重建显示、重连采集并请求恢复后的首帧为关键帧，输入后端在连接失效后
按共享的最新端点重连。进程退出时按创建顺序的逆序销毁。`--virtual-refresh` / `--virtual-dpi`
当前只保存元数据，不能动态改变 Xvfb 刷新率或 DPI；放大几何可能重建 Xvfb，从而断开该显示上的
X11 客户端。该后端不是 DRM/Wayland 扩展显示器；Windows IddCx、macOS 和 Android 独立多屏仍未完成。
安装包需包含 `xvfb`、`xdpyinfo`、`xrandr`，见[部署说明](deploy/README.md)。

### 查看器窗口（`--ui`）

```bash
# 被控端（另一台机器 / 另一块屏）
cargo run --release -p dfy-cli -- agent --port 21116 --password-stdin --allow-input --fps 60 --bitrate 12000

# 主控端：开窗口看画面，鼠标键盘直接回传
cargo run --release -p dfy-cli -- view --addr 127.0.0.1:21116 --password-stdin --ui --control --seconds 60
```

窗口内 F11 全屏、Esc 关闭、`Ctrl+Alt+Shift+Q` 切换是否把输入发给远端。
同一台机器上自测时，窗口里会看到「窗口套窗口」——这是自捕获递归（远端画面本身就包含这个窗口），
不是渲染缺陷；要看真实效果请用两台机器，或把查看器窗口最小化后看 `--save-first` 落盘的帧。

## 本地诊断 MCP（可选）

`dfy mcp serve` 提供一个显式启用、只读的本地诊断端点，只使用进程的标准输入/输出（按行分隔的 JSON-RPC），不会随应用启动、不安装后台服务、不打开网络监听，也不读取路径、机器标识、会话、剪贴板、输入、凭据或配置。

- 协议：仅实现已测试的 `2025-11-25` 生命周期；不支持无状态的新版生命周期。
- 工具：初始化完成后只提供一个无参数只读工具 `get_diagnostics`，返回产品名、版本、传输方式（`stdio`）和访问级别（`diagnostics_only`）。
- 边界：这是桌面 CLI 能力，Android 应用没有标准输入/输出入口，不在该能力范围内；独立 QA 助手 `dfy-mcp-qa` 仍只是合成数据自测工具，不是本命令。

详见 [docs/LOCAL-MCP-DIAGNOSTICS.md](docs/LOCAL-MCP-DIAGNOSTICS.md)。

| 编码协商 | ✅ 查看端按码流自动切换 H.264/MJPEG 解码器（修复跨平台「连上但没画面」） |
| Android 查看端剪贴板 | ✅ vc9 可选开启、仅纯文本、双向同步、1 MiB 上限，模拟器与 Windows/macOS 被控端实测 |
| macOS 权限自助 | ✅ `dfy permissions [--json|--request]` + 管理器「系统权限」卡片（屏幕录制与辅助功能状态、一键去开启） |
## 项目状态（2026-12）

| 能力 | 状态 |
| --- | --- |
| DFYP/1 协议规范 + Rust workspace | ✅ v1 草案 |
| QUIC + TLS1.3 + DATAGRAM 传输 | ✅ 自测通过（ALPN `dfyp/1`，两端 SPKI 绑定） |
| Windows 采集（DXGI）→ H.264（Media Foundation）→ 串流 → 解码 | ✅ 真实桌面实测 |
| 键鼠注入（SendInput）+ 本地低级钩子采集 + 快捷键停控 | ✅ 16/16 注入实测 |
| 剪贴板双向（拉模式，文本/HTML/PNG/文件列表） | ✅ 实机 + QUIC 端到端测试 |
| 零知识中继（UDP tag 配对 / TCP 降级 / metrics） | ✅ 实机验证（视频 + 24.55 KiB 剪贴板） |
| 一键部署脚本 + Docker Compose | ✅ |
| P2P 打洞（STUN/ICE-lite） | 🚧 已接通 CLI（回环打洞 + QUIC 握手实测通过；视频端到端待真实桌面复核） |
| 会话恢复（重连/安全路径迁移） | 🚧 auth v2每次新路径认证、签名PREPARE/COMMIT、权限只减、epoch/token轮换和共享采集已通过loopback；真实P2P↔Relay自动切换未验收 |
| 上屏 UI（winit 窗口） | ✅ `view --ui [--fullscreen]`：帧渲染、键鼠/滚轮回传、与本地捕获互斥（同机自测会看到 Droste 递归假象，见 design/026 §7.2） |
| 跨平台软件编码（MJPEG 兜底） | ✅ 纯 Rust，编解码往返单测通过 |
| Linux 采集/输入/剪贴板（X11） | 🚧 Xvfb后端测试已执行；跨机与真实桌面应用未验收；Wayland不支持 |
| 文件传输（主控端 → Agent） | ✅ 实机 3 MiB SHA-256 一致；目录/续传/策略已实现 |
| Linux无头虚拟显示（隔离Xvfb） | 🚧 创建/多屏/选定端点采集与输入/调整/销毁后端测试通过；Release和真实DEB已验Agent→View及退出清理，活动杀Xvfb后188/188解码、0失败，输入换端点真实重连通过；非OS扩展显示器，网络输入/跨机/长稳未验收 |
| Windows虚拟显示（IddCx） | ✅ 真扩展屏：IddCx 驱动发布独立第二屏（物理屏不变、不镜像），任意查看端可串流；输入限定在该屏内。安装包可携带驱动载荷（`build-installer.sh --vdisplay-dir`）；驱动为测试签名，正式分发需 EV/WHQL |
| 桌面 Manager 连接与设备保存 | 实现/部分验收：eframe/egui 原生五页；主机地址/会话口令直连、记住口令、一键重连、收藏/重命名/删除已接线；Windows DPAPI、macOS Keychain、Linux secret-tool。Windows 隔离验收通过，macOS/Linux 实机未验，见 E25 |
| 后台被控端与登录自启动 | 实现/部分验收：`dfy host save/run/start/stop/status/startup`；加密恢复、后台运行、Windows 计划任务/Linux 用户 systemd/macOS LaunchAgent 已接线。Windows 仅验证隔离配置启停，未改真实启动项；登录/异常重启三平台未验 |
| Windows 锁屏与交互桌面 | 实现/未实测：只读检测，仅 Default 可用；非交互桌面暂停采集/拒绝输入/清理按住状态，恢复请求关键帧。不绕过 UAC/UIPI；无物理锁屏实测 |
| macOS / Android | 🚧 macOS：从图形界面/终端启动的被控端 视频+键鼠+剪贴板 全部实测通过（含 5120×2880），后台登录项因自签名身份拿不到「辅助功能」需 Developer ID；Android：查看端视频/剪贴板实测通过，被控端仅模拟器内验收 |
| Android 保活与授权 | 实现/未实测：可选开机提醒、WAKE_LOCK、mediaProjection typed foreground service/常驻通知已接入；Android 14+ 类型与 Android 15+ 开机启动限制已考虑。重启/进程死亡必须重新授权；真机/厂商保活未验 |
| MSRV 1.75 | 未解决：声明仍为 1.75，但 94 个锁定依赖要求更高版本；本机仅 rustc/cargo 1.100，无 1.75 工具链 |
| Windows 新安装验收 | 进行中：更新前 0.2.0 与旧哈希已留档，新安装结果待补；不代表签名、公证或公开发布 |
| 原生四端 UI | 实现/部分验收：桌面 eframe/egui Manager + winit/softbuffer Viewer，Android Kotlin/JNI；Flutter 规划已移除。仍有平台交互与真机缺口 |

- 2026-11-25：文件传输接入 CLI（`--recv-dir` / `--send-file`），实机 3 MiB 校验通过；采集线程跨连接复用（重连/迁移不重建采集器）。
- 2026-11-25：会话恢复 v0.1（协议 tag 22/23 + agent 常驻采集线程 + 客户端确认后收帧），e2e 重连续帧测试通过（design/027）。
- 2026-11-25：上屏 UI 接入 CLI（`view --ui [--fullscreen]`）：远端帧渲染、键盘/鼠标/滚轮回传、与本地捕获互斥。同机自测时窗口里会出现「窗口套窗口」，已确认为自捕获递归（agent 采集含 view 窗口的整块桌面），非渲染缺陷；合成帧对照与像素级单测见 `design/026` §7.2。

## 路线图

- **M0** 协议规范 v1 + Rust 骨架 + QUIC 端到端自测（历史基线）
- **M1** Windows↔Windows MVP：采集 → H.264 → 串流 → 解码；键鼠注入；剪贴板；文件传输；查看器窗口（v0.1.0 历史记录）
- **M2** v0.2.2 开发中：NAT 打洞 + relay + 配对 + 安全加固已接线；本轮聚焦简化连接、设备保存、后台 Host 与自启动，最终回归/安装验收仍待补
- **M3** Linux 被控/主控与 Android 双角色基础已落地；Wayland、macOS TCC 后实屏/输入、Android 真机和独立多屏仍待验收
- **M4** Linux 隔离 Xvfb 虚拟显示已接线；Windows/macOS/Android 独立虚拟屏、音频、多屏与性能打磨仍有缺口
- **M5** 公测发布、签名与公证、文档与协议 v1 定稿（尚未完成）

## 图标

全端统一使用用户提供的原始图标（深蓝圆角底/薄荷绿显示器/橙鱼/奶油色指针）：
`assets/icon-source.png` 为源，`python packaging/icons/generate_icons.py` 使用 Lanczos 抗锯齿缩放，生成
Windows ICO、macOS ICNS、Linux PNG+desktop、Android mipmap，接线见
`notes/icons-all-platforms-20261127.md`。

## 许可证

- 代码：**PolyForm Noncommercial License 1.0.0**（见 `LICENSE`）。
  这是 **source-available（源码可见、仅限非商用）** 许可证，**不是 OSI 认定的开源许可证**；
  任何商业使用、商用分发或闭源衍生都不在授权范围内。
- 协议规范文本：Apache-2.0 / CC-BY-4.0（见 `spec/`），这部分与代码许可证独立。

> 用户于 2026-11-27 明确选择“非商用源码可见”，因此原需求中的“完全开源”与本许可证互斥；
> 详见 `notes/LICENSE-DECISION-20261127.md`。

## 更新日志

见 [CHANGELOG.md](CHANGELOG.md)。

## 参与

见 `CONTRIBUTING.md`。安全问题请按 `SECURITY.md` 私下报告，勿公开 issue。

---

*本项目的早期设计参考了开源社区（RustDesk、Sunshine、SudoVDA、scrcpy 等）的**架构思想**；所有代码与协议均为独立实现。*
