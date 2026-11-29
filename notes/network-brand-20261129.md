# 网络自适应、蓝橘品牌与四端页脚（2026-11-29）

本记录对应当前提交 `02a107c782ad60a010f6a4069212b8eb540a10e0`（已推送到
`kanghelyu/dafeiyu-remote` 的 `main`；工作区 `0.2.2`，Windows 11 x64）。所有结果均为本机
或本机回环测量，不是 200 公里公网、两台独立物理设备或企业 SLA 验收。

## 1. 品牌资产

- 源图替换为用户提供的 `assets/icon-source.png`（1254×1254 RGBA，深蓝圆角底、薄荷显示器、橘色鲸鱼、奶油指针），SHA-256 `57ac78c927ea81f9691a35efdd855b6f42be818a24e12ef1db2994029bd2b0fb`；旧源图备份在 `.tmp/brand-refresh-20261129/icon-source-before.png`。
- `packaging/icons/generate_icons.py` 重新生成全平台图标：
  - `assets/icon-512.png` `e52d76056000a133d5370722ac592e23dad9c0f8c90d4fce6920208a56b8d126`
  - `packaging/windows/dfy.ico` `088662afcbdef7dd61d33411717e06019d0a63fbe7468d21654d032fe3704656`
  - `packaging/macos/DFY.icns` `7e23f29b1e6178b5add3046d2ff3bedde0bd2b2a6474b157370ececd5adacbb8`
- Manager 标题栏通过 `egui` 纹理嵌入 `assets/icon-512.png`（`brand_mark`），不再手绘鱼形；Android 主界面与查看端标题栏使用 `R.mipmap.ic_launcher`。

## 2. 配色与常驻版权

- 统一深海军蓝 + 橘色强调：
  - Manager：底色 `#051042`、卡面 `#0C2A73`、主色 `#FC7300`、文字 `#FAF2DF`。
  - Viewer（softbuffer）：面板 `#0B205F`、强调 `#FC7300`、成功 `#79F7B3`。
  - Android：`UiTheme` 同步为 `#051042`/`#0C2A73`/`#143781`/`#FC7300`/`#70AEFF`。
- 每个 GUI 端底部常驻 `kanghelyu all rights reserved`：
  - Manager：底部状态面板内居中常驻。
  - Viewer：`paint_overlays` 底部 18–20px 覆盖条，不参与工具条命中测试。
  - Android 主界面与查看端：根布局底部 `TextView`，主界面内容为页脚预留 56dp；查看端每次重建布局后重新挂载页脚。
- `strings.xml` 新增 `footer_copyright`（`translatable="false"`）。

## 3. 网络可达性改动

- 桌面 Agent 在 `0.0.0.0` 监听时，额外创建 IPv6-only 伴随监听（同一端口、同一 TLS 身份），使用 `socket2` 显式 `set_only_v6(true)`；曾在 Windows 上尝试单一双栈 socket，实际 IPv4 QUIC 连接超时，因此保留两个独立监听。实现与真实 QUIC 测试见 `crates/dfy-transport/src/endpoint.rs`、`crates/dfy-transport/tests/auth_quic.rs`。
- 客户端按目标地址族绑定：拨 IPv6 时绑定 `[::]:0`，拨 IPv4 时绑定 `0.0.0.0:0`。
- Android 被控端同样在 `0.0.0.0` 时建立 IPv6 伴随监听，接受/认证/关闭两条端点。
- Manager 与 Android 的“可连接地址”优先展示全局可路由 IPv6（拒绝回环、链路本地、ULA），没有时才回退局域网 IPv4；Manager 同时显示“同一局域网”次级地址。
- 内置 STUN 默认值（Google/Cloudflare/小米），`--p2p` 未显式给 `--stun` 时自动解析；默认打洞窗口由 3s 提升到 8s。
- `--p2p` + `--relay` 同时配置时：先尝试 P2P，失败自动回退中继（Agent 与 Viewer 两侧）。Manager 勾选中继后自动给 View/Agent 加 `--auto-path`：先连直连地址，失败自动改用中继；Agent 直连端口被占用时退为仅中继。无对端候选且已配置中继时不再阻塞 stdin 等待粘贴，直接回退（新增 `allow_prompt` 与回归测试）。
- `dfy view --addr` 现接受 `域名:端口`：先按字面 `SocketAddr` 解析，失败则 `lookup_host`，优先非回环 IPv6，否则取第一个地址。
- 中继池已有档案、健康、四种选择策略与 `next_after_failure`；本次未新增托管中继或信令服务。

## 4. 实测

| 项目 | 命令/环境 | 结果 | 不能外推为 |
| --- | --- | --- | --- |
| IPv6 伴随监听真实 QUIC | `cargo test -p dfy-transport --test auth_quic`（Windows） | 新增 `ipv6_companion_accepts_a_real_quic_connection` 通过；lib 22 + auth_quic 12 传输测试通过 | 公网 IPv6 入站或路由器放行 |
| 本机 IPv4/IPv6 会话 | `dfy agent --host 0.0.0.0 --port 25574` + `dfy view --addr 127.0.0.1:25574` / `[::1]:25574`（日志 `.tmp/network-brand-20261129/real-*`） | 两条路径均握手成功，RTT 约 0.4–0.5ms；IPv4 解码 1 帧，IPv6 会话因静态桌面无新帧为 0 帧 | IPv6 视频流、跨网、弱网 |
| 直连失败→中继回退 | 本机 `dfy-relay`（127.0.0.1:24900，tag 0011…eeff）；Agent `127.0.0.1:24470 --auto-path --relay`；Viewer 故意连不可达的 `127.0.0.2:24470 --auto-path` | Viewer 日志“直连不可用，自动改用中继”，中继握手成功，4 秒 168 DATAGRAM/11 重组/11 解码/0 解析失败；另在端口被占用时 Agent 打印“直连端口不可用，仅使用中继”并成功配对 | 本机回环 relay，非公网/跨机；直连超时判定依赖 QUIC 超时 |
| 域名解析→IPv6→视频 | `dfy agent --host 0.0.0.0 --port 25576` + `dfy view --addr localhost:25576 --seconds 3` | 解析到 `::1`，握手成功，254 DATAGRAM / 48 重组 / 48 解码 / 0 解析失败，RTT 0.608ms | 公网 DNS、DDNS、防火墙放行 |
| CLI 回归 | `cargo test -p dfy-cli --bins` | 63 passed / 0 failed（含新增“有中继时不等待粘贴”） | 安装包或跨机 |
| Android 回归与构建 | `JAVA_HOME='D:/agent working/jdk-17'`、`ANDROID_SDK_ROOT='D:/agent working/AndroidSdk'`，`./gradlew --offline testDebugUnitTest assembleDebug` | 10 类 43 tests / 0 failures / 0 errors / 0 skipped；BUILD SUCCESSFUL。APK 19,365,360 字节，SHA-256 `cd0c3aa41c02046412cdb4a1204b44de96db50a5d0a8d89a37714ef6e980bcd0` | 真机、厂商保活、签名发布 |
| Android 目视 | API36 模拟器 `emulator-5554`，重新安装最终 APK | 主界面标题单行、深蓝/橘色、标题栏图标、底部页脚；查看端同主题、同页脚。截图 `.tmp/network-brand-20261129/android-final2-main.png`（`a25d1fa0407959d63d112adddfe85c390ab3e37e47f097f18aaa7bf06dfa7f64`）、`android-final2-viewer.png`（`8b8427547b277c138645afac880778700ca2a1bb46f2c01c424124448192c4fb`） | 真机或真实网络 |
| Manager 目视 | `target/debug/dfy-manager.exe`（Windows 11，1122×752 桌面捕获） | 深蓝/橘色、标题栏图标、页脚常驻；截图 `.tmp/network-brand-20261129/manager-desktop2.png`（`3d209d21ee0f8955d2ff1800077813c6dbc6369556c51a5b062e5390d66ab1c4`） | 高 DPI、窄窗口、macOS/Linux |
| Viewer 目视 | 本机 `dfy agent` + `dfy view --ui --control --seconds 40` | 蓝色工具条、实时统计、底部页脚；截图 `.tmp/network-brand-20261129/viewer-desktop.png`（`b01220e585f8558b13e7d729814a69dcd34ef6d5f4076e6be8936fdab2809fd4`）；截图包含本机桌面，不对外发布 | 跨机视频/输入 |

注：首次启动 `target/debug/dfy-manager.exe` 时 Windows 弹出“Open File - Security Warning”（文件带 Mark-of-the-Web，无签名）；点击 Run 后界面正常。这是本地开发产物的下载标记，不是应用渲染缺陷。

### 4.1 新版会话截图（模拟器 → 本机 Windows）

- 在 Windows 桌面启动全屏固定测试面（`REMOTE_INPUT_OK`），`dfy agent --host 0.0.0.0 --port 24461 --monitor 0 --fps 30 --allow-input`。
- API36 模拟器使用最终 APK，经 `10.0.2.2:24461` 连接；查看端显示“已连接 / dfy-agent”和实时画面，下方为已保存设备与权限开关。
- 采集统计（截图时）：`captured: 324, encoded: 324, frames_yielded: 308, keyframes: 6, capture_errors: 0, encode_errors: 0`。
- 截图 `.tmp/network-brand-20261129/android-demo-scrolled.png`，1080×1920，SHA-256 `a3010e9772ab1880edfcca17f59929badd58a5b78069ec1ebfe8b60aa26a1f6d`。画面为固定测试内容，不含个人桌面。
- 该截图拍摄于 `776429c0…91e2` 包；最终包 `cd0c3aa4…bcd0` 只把域名解析改为优先全局 IPv6，界面与本次路径未变。
- 这是模拟器到本机的 UDP 直连（`10.0.2.2`），不是公网/真机/200 公里验收。

## 5. Windows Release 与覆盖安装

- `cargo build --release -p dfy-cli -p dfy-manager -p dfy-relay`（exit 0）。
- Inno Setup 静默模式在本环境被 Windows 安全提示拦截并直接返回 0（未安装）；改为图形向导手动 Run/Next/Install 后成功覆盖安装。
- 安装器 `.tmp/network-brand-20261129/installer2/dafeiyu-0.2.2-windows-x86_64-setup.exe`，13,557,601 字节，SHA-256 `95361dbf7c5c9568795127f6b63934d2457bdc469ab41c6c1ff358972a4c3407`。
- 安装后 `%LOCALAPPDATA%\Programs\Dafeiyu Remote`：
  - `dfy-manager.exe` SHA-256 `a7984ff719c55b5737accd748f1f629312d468131ce18f3b6157f56c747d1a2a`，与 `target/release` 一致；
  - `dfy.exe` SHA-256 `67af8ce24aaebb0f73385e1bd694d37476d4bb19b69808f3c782f5541898f298`，与 `target/release` 一致；`--version` 返回 `dfy 0.2.2`。
- 安装版 Manager 实际启动截图 `.tmp/network-brand-20261129/manager-installed.png`（SHA-256 `a021834581c09b940689640b084edd587c96a5994bb4c573fa2d7c001111797a`）：蓝橘界面、标题栏图标、底部版权行均可见。
- 未做代码签名；静默安装被拦截的原因未继续深挖，未把“图形向导成功”写成静默安装通过。

## 6. 介绍网页更新

仓库 `D:\agent working\dafeiyu\.tmp\kanghelyu-homepage`（GitHub Pages，`main`）：

- `apps/dafeiyu/index.html` 全页由薄荷/金色改为深海军蓝 `#051042` + 橘色 `#ff9a3d`/`#FC7300`，卡片/边框/光晕/按钮同步；保留原有版式与响应式断点。
- 图标替换为新图：`assets/favicon.png`、`icon-256.webp`、`apple-touch-icon.png`、`icon.png` 均由 `assets/icon-512.png` 生成。
- 首屏换成本轮实拍：Windows 管理端（`manager-navy.webp`）与 Android 查看端新版会话（`windows-on-android-new.webp`）。
- 新增“02 / 新界面”区块（管理端 + Android 被控端），后续章节顺延为 03–07；新增两张特性卡：“直连优先，走不通再换路”和“连过一次，下次一键”。
- 文案补入 IPv6/STUN/中继自动回退与域名地址；边界区明确“对称 NAT/CGNAT 下需自建中继”“200 公里公网/跨运营商/弱网长稳未完整验收”。
- 页脚加入 `kanghelyu all rights reserved`；`projects.html` 与 `assets/js/projects.js` 的中英文项目卡同步网络说明。
- 本地 `python -m http.server 8766` 验证：桌面 1440 与移动 390 视口 `scrollWidth == clientWidth`（1440/1425 与 390/390），无横向溢出；截图 `.tmp/site-desktop2.png`、`.tmp/site-mob-cdp.png`。
- 演示区仍保留上一轮验收截图与回执，并在脚注注明“当前蓝橘界面见下方新界面”，没有把旧画面冒充新构建。
- 提交 `9c861f2` 已推送到 `kanghelyu/kanghelyu.github.io` 的 `main`；Pages 构建状态 `built`，`https://kanghelyu.org/apps/dafeiyu/assets/demo/manager-navy.webp` 返回 200。

## 7. 仍然缺失（不得宣称企业级已达成）

- 没有托管公网中继/会合服务，也没有自动信令：对称 NAT/CGNAT 下仍需运营方提供 `--relay` 与 tag/key，或双方具备可入站 IPv6。
- P2P 候选仍需人工交换（`--peer`/粘贴）；本次只保证“有中继时立即回退、不阻塞”。
- 未实现 UPnP/NAT-PMP/PCP、多网卡候选枚举、P2P IPv6 候选与多族打洞、中继池自动故障转移循环。
- 未做 200 公里、跨运营商、弱网/丢包/限带宽、长稳或并发公网验收；模拟器与回环结果不构成实机/公网结论。
- macOS/Linux 新配色与新图标的目视、签名/公证、Windows 代码签名仍未完成。
