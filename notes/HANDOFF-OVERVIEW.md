# 总览交接（HANDOFF OVERVIEW）— 大肥鱼远程 / Dafeiyu Remote

> 一页读完项目现状。最后更新：2026-11-29，对应 `main` 提交 `27a6a08` 与发布 `v0.2.2+ci3`。
> 细节见 `notes/handoff-20261129.md`（本轮状态）、`notes/HANDOFF.md`（许可证、路径地图、门禁、避坑）与 `docs/STATUS.md`（证据账本）。

## 1. 一句话状态

四端（Windows / macOS / Linux / Android）0.2.2 蓝橘版已由 CI 构建并公开为 `v0.2.2+ci3`（10 个安装包，三平台 CI 全绿，Windows 安装/升级/卸载 E2E 在 CI 通过）；
但**公网可用性尚未达标**：没有托管中继与自动信令，P2P 候选仍需人工交换，200 公里、跨运营商、对称 NAT/CGNAT 与弱网长稳均未验收。

## 2. 产品构成

| 端 | 角色 | 入口 |
| --- | --- | --- |
| Windows | 被控 + 查看 + 管理 | `dfy-manager.exe`（GUI）、`dfy.exe`（CLI：agent/view/selftest/host） |
| macOS | 查看 + 管理（被控能力未实现） | `Dafeiyu Remote.app`（Manager）、`dfy`/`dfy-relay` |
| Linux | 被控（X11）+ 查看 + 管理 | DEB/RPM 安装 `dfy`/`dfy-manager`，可选 systemd 用户服务 |
| Android | 查看 + 被控（投屏授权） | 签名 APK，同一个应用内切换 |

协议：QUIC/TLS 1.3，auth v2 + Argon2id 口令；视频走 DATAGRAM（H.264/MJPEG），另有输入、剪贴板、文件、音频通道。
网络路径：直连 → P2P（STUN 打洞）→ 自建中继，查看端默认 `--auto-path` 自动选择并在失败时回退。

## 3. 能力总览（诚实口径）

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

## 4. 网络现状与最大缺口

已实现：IPv4/IPv6 双栈监听（同端口同身份）、按目标地址族绑定、域名优先全局 IPv6、内置 STUN（Google/Cloudflare/小米）、8s 打洞窗口、有中继时 P2P 无候选立即回退、直连失败自动转中继、Windows 交互桌面门控、会话迁移与路径探测。

未实现（决定"200 公里连不上"的根因）：

1. **没有托管中继与会合服务**：对称 NAT/CGNAT 下双方都无法直连，需要运营方提供 `--relay` 与匹配 tag/key；目前只能自建。
2. **没有自动信令**：P2P 候选靠 `--peer` 人工交换；Manager 未做到"只填设备 ID 就能连"。
3. **无 NAT 穿透增强**：UPnP/NAT-PMP/PCP、多网卡候选、P2P IPv6 候选、中继池自动故障转移均未做。
4. **公网实测缺失**：跨运营商、丢包/限速、长稳未测。

## 5. 构建与发布

- 版本：workspace `0.2.2`；Android `versionCode 6` / `versionName 0.2.2`。
- 发布方式：`git tag -a vX.Y.Z -m ... && git push origin vX.Y.Z` 触发 `.github/workflows/release.yml`，自动产出并发布恰好 10 个安装包（Windows setup、Linux x86_64/arm64 DEB+RPM、macOS x86_64/arm64 PKG+DMG、Android APK）。
- 发布前必须 `main` 三平台 CI 全绿；`+ciN` 构建元数据可用于同版本重建。
- 当前公开版本：`v0.2.2+ci3`；网页下载区已同步（`kanghelyu.github.io` 提交 `7e2253e`）。
- 门禁命令（本机 Windows）：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`python docs/requirements/split-and-verify.py --check`、`python packaging/generate_sbom.py --check`、`python packaging/tests/smoke.py`。

## 6. 已验证范围与边界

- 有证据：Windows 本机采集/编码/输入、本机回环中继回退、IPv4/IPv6 本机握手、Windows↔Debian 13 QEMU、Windows↔API36 模拟器（视频/输入/文件/剪贴板部分）、Linux Xvfb 全链路、CI 全平台打包与安装 E2E。
- 没证据：两台独立物理设备跨公网、对称 NAT/CGNAT、200 公里、跨运营商、弱网长稳、macOS 新 UI 目视、物理 Android 真机、Windows 锁屏/UAC 受控（明确不绕过）、Wayland、Windows IDD 驱动装机。
- 结论：当前是"可安装、可同机/局域验证的多端远控"，不是"企业级公网稳定"。

## 7. 建议下一步（按价值）

1. 部署托管中继 + 最小会合/信令（设备 ID → tag/key），Manager 只填 ID；两台物理机跨网实测。
2. P2P 自动化：候选自动交换、UPnP/NAT-PMP、多网卡/IPv6 候选、NAT 类型矩阵。
3. 物理 Android 真机安装 `v0.2.2+ci3` 并复测被控/查看/保活。
4. 本机图形向导安装最新 Release 并目视；记录安装后哈希（静默安装会被安全提示拦截）。
5. macOS 签名/公证与 `.app` 实机目视；Windows IDD 与 Wayland 依次推进。

## 8. 文档索引

| 文档 | 作用 |
| --- | --- |
| `docs/STATUS.md` | 逐项验证账本（E25 生命周期/凭据、E26 网络/品牌、E27 发布） |
| `docs/FEATURE-MATRIX.md` | 需求 → 实现 → 证据 → 缺口的完整矩阵 |
| `docs/requirements/INDEX.md` | 原始需求入口（原文不可改） |
| `notes/handoff-20261129.md` | 本轮详细交接与发布证据摘要 |
| `notes/HANDOFF.md` | 许可证红线、绝对路径地图、门禁与避坑（工作区版本未提交） |
| `notes/network-brand-20261129.md` | 网络/品牌证据与发布哈希表（第 8 节） |
| `notes/connection-background-lifecycle-20261129.md` | 保存设备、后台 Host、自启动证据 |
| `notes/android-signing-release-20261128.md` | Android 签名与公开 Release 流程 |
