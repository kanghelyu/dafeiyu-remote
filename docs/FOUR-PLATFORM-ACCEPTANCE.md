# Dafeiyu four-platform acceptance checklist

Use this checklist for a **specific build**, not as a product-wide pass. Save the package SHA-256, source commit plus local changes, OS version, architecture, and the observed outcome for each row. Keep build, package inspection, native launch, and live-session evidence separate. Record `not tested` rather than borrowing an older release's result.

## 1. Before starting

- Use dedicated test devices or disposable test machines on a private network you control. Obtain consent from both sides before starting a session. Use temporary credentials and synthetic content; do not record credentials, addresses, clipboard contents, or screen contents from everyday use.
- Start in the normal security configuration. If installation, display capture, or input is blocked by policy, record the blocker. Do not bypass it. Do not enable host autostart, unattended access, or optional background services for this check.
- For any package copied between machines, compare against its recorded SHA-256. A debug signature or local unsigned build is not a release trust check.

## 2. Native launch and accessibility

| Platform | Pass condition | Evidence to keep |
|---|---|---|
| Windows x64 | Installer opens and exits cleanly without optional persistence on a disposable Windows test machine. From the installed app, open Manager and verify the five connection fields have useful Narrator names, correct tab order, and masked secrets. | Build identity, install/launch result, Narrator label names, any error. |
| macOS Apple silicon and Intel | Open the correct PKG/DMG via the normal OS path. Confirm the expected GUI app and CLI payload, then launch Manager and check five field names with VoiceOver. Test each architecture separately; an inspected package is not a successful launch. | Architecture, OS version, artifact hash and signing state, launch and accessibility outcomes. |
| Linux DEB and RPM | On matching Debian/Ubuntu and Fedora hosts, verify the launcher opens Manager, the expected icon is present, and neither installation nor a GUI-only launch enables an optional service. Test receive/control features only in the supported session type, and annotate X11 versus Wayland. | Distribution, architecture, package identity, launcher result, and service state. |
| Android ARM64 physical device | Confirm current build installed normally, TalkBack labels each connection field, alerts only on state changes rather than periodic refreshes, and does not read secrets automatically. Accept capture once through the system prompt, revoke it, and confirm the app visibly stops sharing. A device using 16 KiB pages is a separate case from ZIP/ELF alignment inspection. | OS and page size, ABI, artifact hash, authorization and TalkBack outcome. |

## 3. One consented local session per implemented role

Send an intentional connect request to a test host, observe explicit authorization on that host, verify a synthetic view-only session first, and then intentionally grant input for a synthetic target. Verify disconnect from each side and that the host indicators clear. Test clipboard transfer only with an intentionally shared, non-sensitive marker and only where implemented. An unsupported role is `not applicable`, not a pass.

Exercise a wrong password and a denied/revoked capture using the normal UI. Both must fail without sending screen or input data. For relay behavior, use only an already approved private test relay; record whether a direct or relay path actually carried the session. Do not infer cross-network reliability from a local session.

## 4. Stop and report

Record pass/fail/not tested per row, reproducible steps for failures, and which test host or authorization is missing. Do not publish from a validation run. Before any release claim, keep the native launch evidence and compare the final signed package hashes again.

