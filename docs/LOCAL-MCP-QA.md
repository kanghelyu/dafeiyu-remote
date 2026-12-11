# Local MCP companion

Dafeiyu's `dfy-mcp-qa` is an opt-in **local stdio** MCP server for diagnostics of synthetic QA data. It is separate from the desktop app, relay, and Android APK. It has no background service, network listener, filesystem tools, device or session controls, or persistent setup. Do not expose it over the network.

## Install and connect

1. Build for the matching host with `cargo build --release --locked -p dfy-mcp-qa`, or extract the matching portable ZIP into a separate folder.
2. For Windows, macOS, or Linux, configure the client's local stdio command to the absolute path of `dfy-mcp-qa` (Windows: `dfy-mcp-qa.exe`). Do not pass secrets. If your extractor doesn't preserve Unix executable bits, mark only that verified file executable.
3. On Android, build the corresponding Rust target using the Android NDK. This is a standalone developer/QA executable, not an APK or a phone service. For a deliberately authorized test phone, use a developer-controlled stdio bridge to the exact ABI-matched executable, then remove the test copy. No client should receive general ADB access. The standalone arm64 developer executable passed the synthetic stdio smoke on an authorized physical phone and was removed afterward. It is not part of the APK.

An optional portable archive can be built using `python packaging/mcp/make_companion.py --binary <trusted-built-binary> --target <target-triple> --output-dir <existing-separate-folder>`. Omit the output directory to validate the candidate and print the would-be ZIP hash without writing anything. The packager validates architecture headers and the expected Android/Linux interpreter. This is a header check, not binary provenance, code signing or a runtime test. Verify the embedded binary SHA-256 against the manifest before executing.

## Tools and resources

- `qa_service_status`: compile target, service version, framing limit and scope. It does not inspect the environment, application or phone.
- `qa_platform_contract`: synthetic fixture boundary for Windows, macOS, Linux or Android. A platform argument is a label, not a host detection result.
- `qa_validate_revocation`: classify at most 128 caller-supplied unsigned synthetic frame/epoch pairs around a stop boundary. Returns bounded counts, not payloads. Does not test OS consent, callback delivery, transport revocation or a live remote session.
- `dafeiyu://qa/service` and `dafeiyu://qa/platforms`: fixed JSON resources. Other URIs are rejected. There are no subscriptions or resource templates.

The server implements these features under [2026-07-28 discovery](https://modelcontextprotocol.io/specification/2026-07-28/server/discover) and the [2025-11-25 initialize handshake](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle). The transport is UTF-8 newline-delimited JSON-RPC. A line above 16 KiB is rejected and terminates the process.

## Verification

`cargo test --locked -p dfy-mcp-qa` and `python crates/dfy-mcp-qa/tests/stdio_smoke.py <executable>`. The smoke test exercises real pipes, both revisions, synthetic platform labels and revocation cases, static resource discovery, denied requests, and oversized framing. Run `python packaging/mcp/test_make_companion.py` for packager checks. Record native smoke separately from cross-compilation.

| Platform | Evidence for expanded companion |
| --- | --- |
| Windows x86-64 | Release build, four unit tests and live stdio smoke passed. |
| macOS Apple Silicon | Native arm64 release build, four unit tests and live stdio smoke passed. |
| macOS Intel | Current source cross-check passed; no native execution. |
| Linux x86-64 | Exact companion protocol compiled in a Rust archive, linked with native GCC, and passed live stdio smoke on Linux. This does not verify Dafeiyu's Linux desktop app. |
| Android arm64 | Separate developer executable linked, hash verified on host and physical handset, and live stdio smoke passed on the handset. The helper was removed afterward; the regular app was unchanged. |
| Android x86-64 | Source check passed; no native execution evidence. |

