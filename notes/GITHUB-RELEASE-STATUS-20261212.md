# GitHub 发布状态（2026-12-12 07:10）

## 结论
- 正式 Release：https://github.com/kanghelyu/dafeiyu-remote/releases/tag/v0.3.1 （Latest，非草稿、非预发布）
- 附件 11 个：Windows setup、macOS arm64/x86_64 的 PKG 与 DMG、Linux amd64/arm64 的 DEB、x86_64/aarch64 的 RPM、Android APK、SHA256SUMS。
- 最近一次 release 触发运行 run `48892838768`（提交 `8ba9377`）：14 个任务全部 success，含 `发布 GitHub Release`。
- 最近一次 CI 运行 run `48892836629`（提交 `8ba9377`）：windows / ubuntu / macos 三个成员全部 success。
- Linux 端到端验收（对 GitHub 上的实际附件）：`dafeiyu_0.3.1_amd64.deb` 在 Ubuntu 上 `dpkg -i` 从 0.3.0 升级到 0.3.1 成功；`dfy`/`dfy-manager`/`dfy-relay` 均报 0.3.1；`verify-deb.sh` PASS；`dfy mcp serve` stdio 烟测 PASS；X11 下 `dfy view --help` 正常。

## 仍存在的 GitHub 侧历史红点（不改写历史）
- 早先的 run `48830200040`、`48887601512`、`48890902138` 等 release 运行在 macOS 任务上失败过（artifact 名字匹配问题），对应提交已被后续修复取代；这些 run 的历史结论不会改变。
- 提交 `d8250a8`、`1f2ffa2` 的 CI（`48830197753` 等）因打包烟测断言过期而红，已在 `663c918` 之后修复并验证。

## 本轮修复的流水线问题（含提交）
- `release.yml`：macOS 安装包任务按名字分别下载归档与 Manager（二者的 artifact 名只差前缀，单个 glob 会把 manager 吃掉）。
- `release.yml`：publish 不依赖 build，避免 macOS 成员被取消时整个发布被无声跳过。
- `release.yml` / `dfy.iss`：静默安装不再触发需要交互的驱动脚本；CI 不再尝试在非交互 runner 上做 Inno 端到端安装。
- `ci.yml`：macOS 成员有独立 90 分钟截止；`fail-fast: true`，首个平台失败后不再空耗公共 runner。
- `packaging/tests/smoke.py`：断言跟随上述改动（publish 依赖、归档解包路径）。