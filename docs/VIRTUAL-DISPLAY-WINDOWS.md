# Windows virtual display (true Extend)

Dafeiyu Remote can present a **second, independent Windows desktop** next to the
physical screen. It is implemented by a small user-mode display driver
(`dfy-vdisplay`, IddCx / Indirect Display) that is installed once on the host
machine, plus the capture path in `dfy agent` that finds the new DXGI output and
streams it.

This is what the product calls Extend. It is **not** a mirror of the physical
screen: the virtual monitor has its own wallpaper, taskbar and window set and can
be selected as a normal display in Windows Settings.

```
physical monitor  0,0        1920x1080   (unchanged)
virtual monitor   1920,0     1920x1080   (managed by Dafeiyu Remote)
```

## Requirements

- Windows 11 x64 (validated on Windows 11 26H2, build 10.0.26300).
- **Test signing enabled** for the lab build. The driver is signed with the
  project test certificate (`CN=Dafeiyu VDisplay Test 20261204`), which Windows
  only accepts while test signing is on:
  `bcdedit /set testsigning on` then reboot. Secure Boot must be off for test
  signing. A shippable build needs an EV/WHQL-signed driver instead (see
  "Production signing" below).
- Administrator rights for the one-time driver installation.

## Install (once per machine)

The installer puts the payload under `<install dir>\driver\` and
`<install dir>\tools\`; you can also install by hand from that folder.

1. Right-click `<install dir>\driver\install-vdisplay.cmd` and choose
   **Run as administrator** (the script re-elevates itself if started normally).
2. The script checks test signing, runs `pnputil /add-driver ... /install`,
   creates the root-enumerated device with `devcon install Root\dfyvdisplay`,
   and writes `driver\install-vdisplay.log`.
3. Confirm in Device Manager: display adapter **Dafeiyu Virtual Display Adapter**,
   status "This device is working properly".

Uninstall:

```
pnputil /delete-driver oemNN.inf /uninstall /force
devcon remove Root\dfyvdisplay
```

## Use

- **Manager UI**: 工作台 → 虚拟显示. When the driver is healthy the card shows
  the `后端可用` badge. Set name / resolution / refresh / DPI, press
  **创建虚拟显示**; the new display appears under 现有显示 as
  `显示 #N 已连接桌面 1920×1080 · 60 Hz · 96 DPI`. **删除** removes it.
- **CLI**:

  ```
  dfy vdisplay list
  dfy vdisplay create --width 1920 --height 1080 --refresh 60 --dpi 96 --name dfy-virtual
  dfy vdisplay update --id 0 --width 2560 --height 1440
  dfy vdisplay destroy --id 0
  ```

- **Host agent**: start the agent with `--virtual-displays 1`. The agent creates
  the virtual display, waits up to 10 s for Windows to publish the new DXGI
  output, then captures that monitor (WGC). Log lines:

  ```
  [agent] 虚拟显示 ids=[0]，采集 id=0 endpoint=OS enumeration（物理显示器不变）
  [agent] 显示器 1（\\.\DISPLAY521 1920x1080，DPI 96）→ H264 4000kbps 30fps
  ```

- A viewer session then shows the virtual desktop; the physical screen is not
  touched and can stay usable for other work.

## Verified behaviour (lab, 2026-12-08)

- Driver 0.1.0.18, IddCx 1.2 client on the in-box `IddCx.dll`
  10.0.26100.9818, UMDF 2.25, device `ROOT\DISPLAY\0001`.
- Create → monitor arrival succeeds; Windows lists `\\.\DISPLAY521`
  (`1920,0 1920x1080 primary=False`) next to the physical `\\.\DISPLAY1`.
- Agent captures the virtual monitor via WGC; the streamed first frame
  (1920x1088 BGRA) contains the virtual desktop's own wallpaper and taskbar,
  while the physical screen keeps showing unrelated windows.
- Manager UI create/delete verified; CLI list/update/destroy verified.

## Known limitations

- The lab build is **test-signed**; without test signing the driver will not
  load. Production shipping requires EV or WHQL/attestation signing.
- No HDR / wide-colour path yet (single SDR mode per display, 8-bit BGRA).
- A hard kill of `dfy agent` can leave the virtual display attached; remove it
  with `dfy vdisplay destroy --id N` or the Manager UI.
- Capture of the virtual monitor uses WGC; the DXGI duplication backend is not
  used for the virtual output.
- Linux uses an isolated Xvfb display for the same feature (not an IddCx driver);
  macOS and Android have no equivalent yet.

## Production signing

For an installer that works on stock Windows (no test signing), sign the driver
package with an EV code-signing certificate and submit it through the Microsoft
Partner Center / WHQL (attestation or HLK) flow. The package layout
(`dfy-vdisplay.inf` + `dfy-vdisplay.dll` + `dfy-vdisplay.cat`) and the install
steps above stay the same.

## Behaviour guaranteed since 2026-12-10

- The virtual output is an **additional desktop**: the physical monitor keeps its
  resolution, primary flag and position, and Windows extends the desktop to the
  right of it (e.g. physical `\\.\DISPLAY1` 1920x1080 at (0,0) plus virtual
  `\\.\DISPLAY539` 1920x1080 at (1920,0)).
- Input from the viewer is normalised against the streamed virtual screen only
  (`MonitorRect` + `AgentHandler::new_on_monitor`), so a click never lands on the
  physical screen.
- Outputs are identified by the adapter description reported by
  `EnumDisplayDevices(NULL, …)` (`Dafeiyu Virtual Display Adapter`), so a display
  left behind by a crashed agent is adopted and reconfigured on the next start
  instead of stacking a second virtual screen.
- After a graceful session the display is removed and the desktop returns to the
  physical screen only.
