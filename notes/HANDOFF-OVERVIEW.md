# 总览交接（HANDOFF OVERVIEW）— 大肥鱼远程 / Dafeiyu Remote

> 一页读完项目现状。最后更新：2026-11-29，对应 `main` 提交 `0ca69b9` 与发布 `v0.2.2+ci3`。
> 细节见 `notes/handoff-20261129.md`（本轮状态）、`notes/HANDOFF.md`（许可证、路径地图、门禁、避坑）与 `docs/STATUS.md`（证据账本）。

## 1. 一句话状态

四端（Windows / macOS / Linux / Android）0.2.2 蓝橘版已由 CI 构建并公开为 `v0.2.2+ci3`（10 个安装包，三平台 CI 全绿，Windows 安装/升级/卸载 E2E 在 CI 通过）；
但**用户最看重的公网可用性尚未达标**：没有托管中继与自动信令，P2P 候选仍需人工交换，200 公里、跨运营商、对称 NAT/CGNAT 与弱网长稳均未验收。

## 2. 用户要求台账（第一优先阅读）

> 原始长文 `docs/requirements/000-original-user-prompt.md` 是权威来源（825 行 / 28 模块，SHA-256 `3db9a600…cd4e3`，不得改写或缩范围）。
> 对话中追加的要求同样是需求。下表只做导航与完成度说明，不替代原文；"完成"仅指已实现且有本轮/近期证据。

### 2.1 原始需求的完成度（按模块组）

| 用户要求 | 现状 | 证据 / 缺口 |
| --- | --- | --- |
| 定位：跨平台高性能远程桌面，支持自建中继集群（不是单窗口演示） | 部分 | 四端客户端 + 单台中继可跑；中继集群自动化未做 |
| Windows/Linux/macOS/Android 都同时具备主控与被控 | 部分 | Win/Linux 双角色；macOS 被控未实现；Android 被控仅模拟器证据 |
| 虚拟显示是独立核心模块：无头、多屏、独立控制、改远端分辨率不扰物理屏、故障恢复 | 部分 | Linux Xvfb 全链路已验证（含与已有显示共存）；Windows IDD 仅骨架未签名；macOS/Android 未做 |
| 键鼠：布局/IME、跨 OS 修饰键、映射创建修改导入导出、断线释放 | 部分 | Win/Linux 基本输入与断线释放；IME 与映射编辑器未做 |
| 剪贴板：全格式目标、双向/单向、每连接授权、冲突/大小/安全提示 | 部分 | Win/Linux X11 双向与授权已验；macOS 未实现；Wayland 不支持 |
| 串流：硬编解码、动态质量、低延迟、8 项统计 | 部分 | Windows MF H.264 + 软件 MJPEG；macOS VideoToolbox 缺；Linux 仅软件 |
| 网络：直连/P2P/中继三模式、质量触发切换、可恢复会话迁移（不丢业务进度） | 部分 | 三模式、自动回退与非阻塞迁移已实现；公网真实场景未验 |
| 中继：VPS 一键部署、不限数量管理、延迟测优、健康与自动故障转移 | 部分 | 单台部署脚本、中继池档案与选择策略；自动信令与池级故障转移未做 |
| Android 专属：权限受限要说明但不取消被控 | 部分 | 前台服务/MediaProjection/开机通知已接；真机与厂商限制未测 |
| 安全：auth v2、Argon2id、迁移保持安全状态、每连接授权 | 部分 | 实现并有负测；需持续审计 |
| UI：设备/历史/收藏/设置、会话工具、当前路径与服务器、1 分钟配置中继 | 部分 | 设备保存/收藏/一键重连/路径显示已完成；历史记录与"1 分钟中继"未达 |
| 测试：指定平台组合 × P2P/Relay × 场景 | 部分 | 本机、同机 QEMU、模拟器、回环已覆盖；公网组合缺 |
| 发布：各平台安装物、合规、可复现构建 | 已实现（安装包） | 10 个安装包/版本；Win/mac 未签名、未公证 |
| 工程原则：不中途缩成 MVP、不虚报、平台能力按真实证据记账 | 遵守 | 本文件与 STATUS 的证据分级 |

### 2.2 对话中追加的要求（逐条）

| 用户原话要点 | 现状 | 证据 / 缺口 |
| --- | --- | --- |
| "交互和 ui 太烂了，要和 uu 远程或者开源远控一样好，适配各种分辨率，原生渲染，交互简洁功能清晰" | 部分 | 四端界面重做、图形表单；高分屏/窄窗口/多 DPI 未全测 |
| "所有端的 ui 都打磨好，要有审美，不要只是能用" | 已完成（界面层） | 蓝橘主题、图标、排版、页脚，截图在 STATUS |
| 产品名"大肥鱼远程"，四端称谓一致 | 已完成 | 标题/安装包/网页一致 |
| "图标太丑了，我原图是弧边的"；"不要自己画个丑鱼，软件内图标用图里这个" | 已完成 | 用户源图生成全平台图标，不再手绘 |
| "所有端的软件顶端或低端常驻 kanghelyu all rights reserved" | 已完成 | Manager / Viewer / Android / 网页页脚 |
| 审美配色为蓝橘调 | 已完成 | `#051042` / `#FC7300` 统一 |
| "登录太恶心了，做到最简，密码不少于 6 位即可"；"手机端怎么还要填 16 位码" | 已完成 | 6+ 位口令，16 位码流程移除（E25） |
| 全端可选开机/登录自启动与后台保活 | 部分 | Windows 计划任务、systemd 用户单元、LaunchAgent、Android 前台服务+开机通知；真机/厂商保活未测 |
| "uu 在屏幕锁定状态下都可以操作电脑，并且不需要手动开启什么权限" | 边界（未达成） | 不绕过 UAC/安全桌面；Android 必须系统授权投屏；没有宣称锁屏控制 |
| 多端 UI 一致、称谓一致、多设备保存、"连一次就不用改" | 已完成（界面层） | 设备与口令保存到系统安全存储、一键重连 |
| "虚拟屏最好修到有物理屏幕也可以用，和 uu 一样" | 部分 | Linux 已验证新虚拟屏与已有显示共存；Windows IDD 未签名；Android 多虚拟屏未做 |
| "远控根本连不上，p2p、内网穿透什么的感觉都没做好，离着 200 公里就连不上了" | **未达成（首要缺口）** | 无托管中继/会合/信令；200 公里、跨运营商未测 |
| "p2p 应该尽量远，各种穿透、隧道自适应，不应该让用户试验，直接连上" | 部分 | 内置 STUN、有中继立即回退、直连失败自动转中继；候选自动交换、UPnP/NAT-PMP、多网卡/IPv6 候选未做 |
| "要达到企业级别稳定性和网络环境、适应性" | 未达成 | 缺公网/弱网/长稳/并发验收与托管基础设施 |
| "4 端软件有问题都要同步改" | 已完成（本轮） | 同版本 `0.2.2` 四端构建与发布 |
| "做完后网页也更新" | 已完成 | 站点改为 v0.2.2+ci3，Pages 已部署（`7e2253e` / `46273680841`） |
| "release 挂那么多又是何意味，只放安装包不就行了"；说明写各端直链 | 已完成 | Release 恰好 10 个安装包，说明含逐个直链 |
| 网页"讲人话"、真实截图、全面重写、个人主页 app 页入口 | 已完成 | 首屏与新界面用本轮实拍；未逐按钮点击复核 |
| Android "未签名，用 Android Studio 签名发布"；安装不能出现两个 | 已完成 | CI 签名 APK（versionCode 6）；单 LAUNCHER（`v0.2.1+ci2` 起） |
| "win 端目前电脑上安装的版本还是垃圾"（要最新） | 部分 | E26 已用 GNU 0.2.2 覆盖安装并目视；本次 MSVC Release 包未在本机重装 |
| "android 和 linux 虚拟机实测了吗，真的自己用一遍" | 部分 | API36 模拟器与 Debian 13 QEMU 已实际操作；物理真机未测 |
| mac 端"远端是最新版，下载下来改" | 已完成（构建层面） | macOS 由 CI 构建发布；本机未目视 macOS 新版 UI |
| 打包、发布全端最新版 | 已完成 | tag、10 包、直链 206、APK 签名校验（E27） |

### 2.3 长期红线（每次改动都要守住）

1. 未经明确要求不推送、不改公开 Release；提交不含私钥、证书、keystore、中继配置、CI token、UU 研究资料。
2. 不用编译、mock、回环、模拟器、同机 QEMU 冒充物理真机/公网/企业级验收。
3. `Cargo.toml` 保持 MSRV 1.75 声明；平台代码用 `#[cfg]` 隔离（注意：锁定依赖已要求更高版本，MSRV 实际未通过，见 E25）。
4. 每项可验证改进同步更新 `docs/STATUS.md`、`docs/FEATURE-MATRIX.md` 与对应 `notes/*`（`notes/*` 是白名单）。
5. 许可证为 PolyForm Noncommercial 1.0.0（非 OSI 开源），不得宣称商用授权。

## 3. 产品构成

| 端 | 角色 | 入口 |
| --- | --- | --- |
| Windows | 被控 + 查看 + 管理 | `dfy-manager.exe`（GUI）、`dfy.exe`（agent/view/selftest/host） |
| macOS | 查看 + 管理（被控未实现） | `Dafeiyu Remote.app`（Manager）、`dfy`/`dfy-relay` |
| Linux | 被控（X11）+ 查看 + 管理 | DEB/RPM 安装 `dfy`/`dfy-manager`，可选 systemd 用户服务 |
| Android | 查看 + 被控（投屏授权） | 签名 APK，同一应用切换 |

协议：QUIC/TLS 1.3，auth v2 + Argon2id 口令；视频走 DATAGRAM（H.264/MJPEG），另有输入、剪贴板、文件、音频通道。
网络路径：直连 → P2P（STUN 打洞）→ 自建中继，查看端默认 `--auto-path` 自动选择并在失败时回退。

## 4. 能力总览（诚实口径）

图例：✅ 实现且有本轮/近期证据；◐ 实现但证据有限或仅模拟器/回环；○ 骨架/未实现。

| 能力 | Windows | Linux | macOS | Android |
| --- | --- | --- | --- | --- |
| 屏幕采集 | ✅ WGC 优先/DXGI 回退 | ✅ X11（Xvfb 已验证） | ○ 未实现 | ◐ MediaProjection（模拟器） |
| 编码 | ✅ MF H.264 + 软件 MJPEG | ✅ 软件 MJPEG | ○ VideoToolbox 缺 | ◐ 软件 |
| 输入注入 | ✅ SendInput | ✅ XTest/XInput2 | ○ 未实现 | ◐ 触摸/按键（模拟器） |
| 剪贴板/文件 | ✅ | ✅ X11 | ○ | ◐ 文件/剪贴板有限 |
| 被控端 | ✅ 含后台 Host/登录自启 | ✅ CLI + systemd 用户服务 | ○ | ◐ 前台服务 + 可选开机通知 |
| 查看端 | ✅ | ✅ | ✅ CLI/Viewer（未目视新版 UI） | ✅（模拟器证据） |
| 管理界面 | ✅ 图形表单/设备保存/一键重连 | ✅（CI 构建，实机未目视） | ◐ .app 包存在，未目视 | ✅ 同应用 |
| 虚拟显示 | ○ IDD 骨架未签名 | ✅ Xvfb | ○ | ○ 多虚拟屏 |
| 签名/公证 | ○ 未签名 | ○ | ○ `-unsigned` | ✅ CI 签名 APK |
| 真机/公网验收 | ◐ 本机 + 同机 QEMU | ◐ QEMU/CI | ○ | ◐ 仅模拟器 |

## 5. 网络现状与最大缺口

已实现：IPv4/IPv6 双栈监听（同端口同身份）、按目标地址族绑定、域名优先全局 IPv6、内置 STUN（Google/Cloudflare/小米）、8s 打洞窗口、有中继时 P2P 无候选立即回退、直连失败自动转中继、Windows 交互桌面门控、会话迁移与路径探测。

未实现（决定"200 公里连不上"的根因）：

1. **没有托管中继与会合服务**：对称 NAT/CGNAT 下双方都无法直连，需要运营方提供 `--relay` 与匹配 tag/key；目前只能自建。
2. **没有自动信令**：P2P 候选靠 `--peer` 人工交换；Manager 未做到"只填设备 ID 就能连"。
3. **无 NAT 穿透增强**：UPnP/NAT-PMP/PCP、多网卡候选、P2P IPv6 候选、中继池自动故障转移均未做。
4. **公网实测缺失**：跨运营商、丢包/限速、长稳未测。

## 6. 构建与发布

- 版本：workspace `0.2.2`；Android `versionCode 6` / `versionName 0.2.2`。
- 发布方式：`git tag -a vX.Y.Z -m ... && git push origin vX.Y.Z` 触发 `.github/workflows/release.yml`，自动产出并发布恰好 10 个安装包（Windows setup、Linux x86_64/arm64 DEB+RPM、macOS x86_64/arm64 PKG+DMG、Android APK）。
- 发布前必须 `main` 三平台 CI 全绿；`+ciN` 构建元数据可用于同版本重建。
- 当前公开版本：`v0.2.2+ci3`；网页下载区已同步（`kanghelyu.github.io` 提交 `7e2253e`）。
- 门禁命令（本机 Windows）：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`python docs/requirements/split-and-verify.py --check`、`python packaging/generate_sbom.py --check`、`python packaging/tests/smoke.py`。

## 7. 已验证范围与边界

- 有证据：Windows 本机采集/编码/输入、本机回环中继回退、IPv4/IPv6 本机握手、Windows↔Debian 13 QEMU、Windows↔API36 模拟器（视频/输入/文件/剪贴板部分）、Linux Xvfb 全链路、CI 全平台打包与安装 E2E。
- 没证据：两台独立物理设备跨公网、对称 NAT/CGNAT、200 公里、跨运营商、弱网长稳、macOS 新 UI 目视、物理 Android 真机、Windows 锁屏/UAC 受控（明确不绕过）、Wayland、Windows IDD 驱动装机。
- 结论：当前是"可安装、可同机/局域验证的多端远控"，不是"企业级公网稳定"。

## 8. 建议下一步（按价值）

1. 部署托管中继 + 最小会合/信令（设备 ID → tag/key），Manager 只填 ID；两台物理机跨网实测。
2. P2P 自动化：候选自动交换、UPnP/NAT-PMP、多网卡/IPv6 候选、NAT 类型矩阵。
3. 物理 Android 真机安装 `v0.2.2+ci3` 并复测被控/查看/保活。
4. 本机图形向导安装最新 Release 并目视；记录安装后哈希（静默安装会被安全提示拦截）。
5. macOS 签名/公证与 `.app` 实机目视；Windows IDD 与 Wayland 依次推进。

## 9. 文档索引

| 文档 | 作用 |
| --- | --- |
| `docs/requirements/000-original-user-prompt.md` | 原始需求权威原文（不可改） |
| `docs/STATUS.md` | 逐项验证账本（E25 生命周期/凭据、E26 网络/品牌、E27 发布） |
| `docs/FEATURE-MATRIX.md` | 需求 → 实现 → 证据 → 缺口的完整矩阵 |
| `notes/handoff-20261129.md` | 本轮详细交接与发布证据摘要 |
| `notes/HANDOFF.md` | 许可证红线、绝对路径地图、门禁与避坑（工作区版本未提交） |
| `notes/network-brand-20261129.md` | 网络/品牌证据与发布哈希表（第 8 节） |
| `notes/connection-background-lifecycle-20261129.md` | 保存设备、后台 Host、自启动证据 |
| `notes/android-signing-release-20261128.md` | Android 签名与公开 Release 流程 |
