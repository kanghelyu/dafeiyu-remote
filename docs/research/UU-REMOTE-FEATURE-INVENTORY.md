# UU Remote feature inventory and Dafeiyu checklist
2026-11-30. Inventory of publicly documented behavior and selected labels from the supplied installers, not a claim about every hidden setting or underlying implementation. Start with our own design and code. Inspect competitor packages only to resolve a specific blocking question. No installer, third-party code, or package script ran.

## Device and session workflows
| UU behavior | Dafeiyu disposition |
|---|---|
| Same-account sign-in and discovery, target device card, enter full desktop, connection history, saved favorites, manage permission, remove devices | Build an authenticated, self-hostable device list. Preserve explicit manual connection as a fallback; a discovery announcement is not identity. |
| Assistance by device ID and code, copy/share; redeem with recent contacts; code refresh manually or on a Windows timer (off, hourly, 12h, 24h) | Implement short-lived, fingerprint-bearing invitation, revocation and clear host consent. Prefer expiry over fixed shared codes. |
| Trusted passwordless access after host confirmation, client lock, assistance off, approve/deny; assistance can displace active same-account session | Defer trust until per-device scopes and revoke; make takeover explicit, never silently displace a session. |
| Multiple independent device sessions; detach windows; favorites from history | Separate session permissions and state before exposing multi-session. Show any limits rather than claiming unlimited. |
| Portable assisted host and publicly listed CLI | Keep Dafeiyu local CLI and portable package with visible consent, status and stop. No background access by default. |
| macOS host toggle, separate screen/system-audio recording and accessibility, settings links, restart/recovery; focused viewer/input-monitoring for hotkeys | Ship an upfront permission checklist and distinct view-only/interactive states. Test each path on a real Mac. |
| Lock after disconnect; host mute with remote playback; separate restore option | Mature privacy-first feature set. Consent from the host and verify restoration; never conflate privacy with hiding session activity. |
| Windows privacy display off or picture overlay; presets or custom image/preview; local temporary override. Timed recovery and capability/version notices | Defer until host opt-in, obvious local indicator, and independent recovery are tested. Do not make this part of normal second screen. |
| Local/biometric unlock and terminal recovery prompts appear in public listing/resources | Not a second-screen or transport requirement. Do not bypass OS lock or authentication; defer remote administration. |
| Remote wake via compatible target NIC/BIOS and always-on same-LAN helper; optional supported router integration; Android helper may be stopped by OEM | Optional later with explicit setup, no autostart, network changes or hardware claims without verification. |

Sources: [desktop](https://uuyc163.net/help/20241203/40220_1197651.html), [assist](https://uuyc163.net/features/support/index.html), [Mac](https://uuyc163.net/help/macos.html), [App Store](https://apps.apple.com/cn/app/id1642306791), [privacy](https://uuyc163.net/features/privacy/index.html), [custom screen](https://uuyc163.net/blog/20260512-yspbz.html), [auto-lock](https://uuyc163.net/help/20241203/40221_1197695.html), [wake](https://uuyc163.net/features/wol/index.html).

## Displays, quality and audio
| UU behavior | Dafeiyu disposition |
|---|---|
| Existing screen selection with per-screen tabs, open multiple streams in separate windows by dragging tabs, close/hide and reopen screens; remove selected virtual display separately | Separate view/close from add/remove. Verify capture identity after hotplug or rearrangement; never fall back to physical output. |
| Manually add virtual output; optional headless workflows; public multi-screen guide lists up to five connected and three virtual screens, plus driver/error recovery | Start with one verified owned Windows output; keep other screens alive, test setup/recovery, extend count only after measured resource limits. Xvfb workspace is not extension. |
| Wireless second screen: discover and select phone/tablet, connected state, host-side resolution/scale/orientation/quality/FPS, touch or pointer, view-only plus local pinch, physical arrangement via OS | P0. Genuine extension beside an existing physical display; view-only default; preserve physical topology. Allow local zoom without sending pointer. Keep separate from remote desktop and headless modes. |
| Wireless second screen documented as one extension, not mirror, no second-screen audio, viewer may initiate but not receive control simultaneously | Preserve as design/reference constraints, not arbitrary parity requirements. No audio or interactive control bundled by default. |
| Super Screen offers a separate high-quality route; inspected Android UI warnings indicate some routes switch all content to it and turn off host displays | Distinct from everyday second screen. Do not emulate turning off physical displays. Public setup details not fully available. |
| Resolution, fit/follow-client, window/fullscreen, manual/auto quality and FPS; separate custom bitrate slider; original-quality mode; high-bitrate mobile data warning | P0. Independent caps. Normal mode 1–120 FPS and 0.1–100 Mbps under current contract, default 60/8. Clearly distinguish desired from actual. Add in-session controls and metered-network UX when verified. |
| Vendor advertises 4K, 144 FPS and up to 500 Mbps, documents runtime GPU/power/network/codec restrictions, and suggests lowering picture quality, resolution or FPS | Record as marketing limits, not our limits or guarantees. Prove high-performance tiers on a lab matrix before opening advanced limits. |
| 4:4:4 true color, platform and GPU/codec gates; sometimes can't coexist with original quality; FAQ says Android viewer does not expose it | Keep out of default controls until encode/decode/display all negotiate support; do not infer HDR from 4:4:4. |
| Viewer/host audio settings, optional direct microphone route, playback while host muted, system audio and separate input concerns | Keep system audio and mic independent and opt-in. Test source/permission, local mute and loss/jitter; never prompt for microphone automatically. |
| Connected statistics include visible FPS, latency/loss guidance; small window and auto-background PiP where documented | Distinguish transport RTT, measured throughput, capture/frame cadence and decode; record a self-test. Add PiP only where supported and with local Stop. |

Sources: [multi-screen](https://uuyc163.net/features/device/index.html), [second screen](https://uuyc163.net/features/wireless-screen/index.html), [quality and GPU limits](https://uuyc163.net/games/index.html), [color limits](https://uuyc163.net/features/color/index.html), [help index](https://uuyc163.net/help/guidelines/index.html), [App Store notes](https://apps.apple.com/cn/app/id1642306791).

## Viewers, input and gaming
| UU behavior | Dafeiyu disposition |
|---|---|
| Mobile side toolbar, device rotation, keyboard, show desktop, all windows | Rework toolbar for persistent disconnect and clear mode. Expose only gates verified for that host OS. |
| Direct touch versus virtual cursor; pinch/zoom; wheel, left/middle/right drag; right-click toggle, relative 3D mouse and pointer-lock tap suppression | Build predictable touch/trackpad/relative modes, with local gestures, release-on-focus-loss and sensitivity on each axis. |
| Android keyboard/mouse over cable or Bluetooth; full keyboard, iPhone/iPad platform input guidance; Mac shortcuts and platform exceptions | Preserve local/system shortcuts, verify an explicit HID keymap, do not guess ambiguous mappings from inconsistent help. |
| Editable buttons for full keyboard/numpad/mouse side buttons; opacity, anchored size/position, lock and grouping; wheel/list folders and slot add/remove/replace | Later modular overlays with per-device profiles, accessibility and explicit editable defaults. |
| Game/office presets, find/download cloud mappings, user share/import codes, save custom layout, combinations and timed macros | Start with local import/export of plain data and human-triggered key chords. Defer timed automation and cloud sharing. No scripts or hidden background input. |
| Virtual Xbox-style pad, physical controls passthrough, gamepad-as-keyboard/mouse, vibration and up to four gamepads; Xbox, PS, Switch and Joy-Con platform limits | Test one real device and button layout first; explicit pass-through versus mapping and rumble. Steam Input guidance does not establish SteamOS support. |
| View-only annotation shown in iOS notes, full-screen/PiP integration callback and device selector | Later scoped annotation and documented APIs; keep annotation separate from host input. Don't treat iOS App Store compatibility list as tested headset UI. |
| Android TV: viewer to Windows, QR sign-in from mobile, LAN and remote network, remote Menu toolbar, list peripherals, auto virtual screen with possible host blanking | TV is optional separate product lane; no auto-blanking. Official minimum Android versions conflict; don't claim a definitive minimum. No verified tvOS or native Steam Deck support from sources checked. |

Sources: [phone](https://uuyc163.net/help/20241203/40220_1197649.html), [keymaps](https://uuyc163.net/features/keyboard/index.html), [grouped buttons](https://uuyc163.net/blog/20250317/41377_1219543.html), [Android](https://uuyc163.net/help/20241203/40221_1197697.html), [iPhone](https://uuyc163.net/help/20241203/40221_1197701.html), [iPad](https://uuyc163.net/help/20241203/40221_1197702.html), [Android TV](https://uuyc163.net/features/tv/index.html), [downloads](https://uuyc163.net/download/index.html), [public integration guide](https://github.com/netease-uuyc/uuremote-integration-guide).

## Data, connectivity and other products
| UU behavior | Dafeiyu disposition |
|---|---|
| File mode on home or in-session; file/dir browser, upload/download, mobile photo/video or picker, batches, Windows bidirectional drag/drop, transfer progress/resume; leaving standalone file mode can close session | Build bounded transfer approval, destination and overwrite preview, progress with pause/resume and optional drag/drop; mobile system picker. Test large/slower links and interruption. No unrestricted remote file access. |
| Optional clipboard text/images/files described in privacy materials; Android resources include send/enable/fail notifications | Default to explicit paste and scoped direction/format; don't infer identical behavior on every OS. No background clipboard sync on Android. |
| NetEase-managed edge routes, LAN/remote, proxy listed, carrier/network diagnostics | Dafeiyu should keep direct/P2P and self-hosted relay, show selected versus measured active route, and disclose untested fallbacks. Vendor's private relay decision logic and self-hosting support are not established. |
| Port forwarding listed as separate advanced feature; terminal/PowerShell and multiple sessions appear in App Store notes | Defer expanded management surfaces. No routable exposure or arbitrary shell in the core remote desktop, companion or MCP. |
| Cloud marketplace, gaming and AI cloud machines, persistent cloud workspace/disk, subscriptions or metered add-ons | Catalog for comparison only. Do not put cloud hosting, AI operation, or monetization into basic Dafeiyu. |
| Help/FAQ, feedback, OS permission guidance, download by platform, product release notes | Add short versioned support guides and redacted diagnostic export. Keep clear distinction between observed, verified and advertised. |

Sources: [files](https://uuyc163.net/features/file/index.html), [mobile transfers](https://uuyc163.net/help/20241210/40220_1199229.html), [drag/drop](https://uuyc163.net/blog/20260427-wjtzcs.html), [clipboard policy](https://uuyc163.net/contact/20240402/40294_1146067.html), [news](https://uuyc163.net/blog/index.html), [gaming cloud](https://uuyc163.net/features/cloud/index.html), [AI cloud](https://uuyc163.net/features/ai-cloud-pc/index.html), [help](https://uuyc163.net/help/index.html).

## Supplied-package corroboration (metadata and UI resources only)
- Android `uuyc_4.48.2.apk`: `com.netease.uuremote`, version code 448002, target SDK 35, compiled against SDK 37, arm64-v8a only in this file. A manifest declaration is not proof a capability operates. Packages still do not establish real clipboard behavior, working port routing, or encoder limits.
- Android UI resource names confirm separate custom bitrate, FPS details, high mobile data warning, view-only, Super Screen, microphone, clipboard, and physical-display-control choices. The Super Screen warnings explicitly distinguish it from extension by explaining host display shutdown. No app execution or decompilation.
- macOS `uuyc_4.48.4.pkg`: outer XAR directory/table shows a signature record (not a signature verification); package metadata names `UURemote.app`, version 4.48.4 build 636, installer scripts present but not run or extracted. Packaging metadata is not evidence of App capabilities.

## Implementation order
1. P0: real Windows second screen; independent frame-rate/bitrate controls and negotiated capability UX; Android view-only and pinned Disconnect. Keep host visibility and permissions intact.
2. P1: verified pairing/device scopes; redacted status, active route and actionable reconnect; accessible input and transfer controls.
3. P2: optional multiview, platform-specific audio/clipboard, device presets and higher stream tiers only against an actual device/network acceptance matrix.

Unverified: the complete live app menu on every release, unsupported/country/staged rollout variants, undocumented proprietary code paths or feature mechanics, vendor latency/headroom measurements, HDR-by-platform, Linux/SteamOS stable availability, automatic relay internals. No more package inspection unless a named gap requires it.
