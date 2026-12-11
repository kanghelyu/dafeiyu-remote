#!/usr/bin/env python3
# SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
"""Check the product's expanded macOS PKG payload without installing it."""
from __future__ import annotations

import argparse
from pathlib import Path
import plistlib
import re
import sys
import subprocess
from tempfile import TemporaryDirectory
import xml.etree.ElementTree as ET

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from native_binary import validate_binary


def regular(root: Path, name: str) -> Path:
    path = root / name
    if path.is_symlink() or not path.is_file() or path.stat().st_size == 0:
        raise ValueError(f"missing or empty regular package member: {path}")
    if not path.resolve().is_relative_to(root.resolve()):
        raise ValueError(f"package member resolves outside component: {path}")
    return path


def validate(root: Path, version: str, target: str, require_app_signature: bool = False) -> None:
    arch = {"x86_64-apple-darwin": "x86_64", "aarch64-apple-darwin": "arm64"}[target]
    dist = ET.parse(regular(root, "Distribution")).getroot()
    options = dist.findall("options")
    if (dist.tag != "installer-gui-script" or len(options) != 1
            or options[0].get("hostArchitectures") != arch):
        raise ValueError(f"Distribution must require exactly {arch}")
    short = re.match(r"[0-9]+\.[0-9]+\.[0-9]+(?=$|[-+])", version)
    if short is None:
        raise ValueError("release version has no valid numeric core")
    expected = {
        "remote.dafeiyu.cli": "/usr/local",
        "remote.dafeiyu.app": "/Applications",
    }
    payloads: dict[str, Path] = {}
    for info in sorted(root.glob("*.pkg/PackageInfo")):
        meta = ET.parse(regular(root, info.relative_to(root).as_posix())).getroot()
        name = meta.get("identifier")
        if (meta.tag != "pkg-info" or name not in expected or name in payloads
                or meta.get("version") != version
                or meta.get("install-location") != expected[name]):
            raise ValueError(f"unexpected metadata or duplicate component: {info}")
        payload = info.with_name("Payload")
        if not payload.is_dir() or payload.is_symlink():
            raise ValueError(f"missing expanded Payload directory: {payload}")
        payloads[name] = payload
    if payloads.keys() != expected.keys():
        raise ValueError("expected exactly one CLI and one GUI component")

    cli = payloads["remote.dafeiyu.cli"]
    gui = payloads["remote.dafeiyu.app"]
    prefix = "Dafeiyu Remote.app/Contents/"
    for binary in ("dfy", "dfy-relay"):
        validate_binary(regular(cli, f"bin/{binary}"), target)
    for binary in ("dfy-manager", "dfy", "dfy-relay"):
        validate_binary(regular(gui, f"{prefix}MacOS/{binary}"), target)
    with regular(gui, f"{prefix}Info.plist").open("rb") as fh:
        info = plistlib.load(fh)
    for key, value in {
        "CFBundleIdentifier": "remote.dafeiyu.app",
        "CFBundleExecutable": "dfy-manager",
        "CFBundleShortVersionString": short[0],
        "CFBundleIconFile": "DFY.icns",
    }.items():
        if not isinstance(info, dict) or info.get(key) != value:
            raise ValueError(f"unexpected app metadata: {key} must be {value!r}")
    build = info.get("CFBundleVersion")
    if not isinstance(build, str) or re.fullmatch(r"[0-9]+(?:\.[0-9]+){0,2}", build) is None:
        raise ValueError("CFBundleVersion must contain one to three dot-separated numeric fields")
    regular(gui, f"{prefix}Resources/DFY.icns")
    if require_app_signature:
        regular(gui, f"{prefix}_CodeSignature/CodeResources")
        subprocess.run(
            ["/usr/bin/codesign", "--verify", "--deep", "--strict",
             str(gui / "Dafeiyu Remote.app")],
            check=True,
        )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path, help="productbuild PKG to inspect")
    parser.add_argument("version")
    parser.add_argument("target", choices=("x86_64-apple-darwin", "aarch64-apple-darwin"))
    args = parser.parse_args()
    try:
        signed = args.package.name.endswith("-signed.pkg")
        if signed:
            subprocess.run(
                ["/usr/sbin/pkgutil", "--check-signature", str(args.package.resolve())],
                check=True,
                stdout=subprocess.DEVNULL,
            )
        with TemporaryDirectory(prefix="dfy-pkg-") as temp:
            expanded = Path(temp) / "expanded"
            subprocess.run(
                ["/usr/sbin/pkgutil", "--expand-full", str(args.package.resolve()), str(expanded)],
                check=True,
            )
            validate(expanded, args.version.removeprefix("v"), args.target, signed)
    except (OSError, ValueError, ET.ParseError, subprocess.CalledProcessError) as exc:
        parser.exit(1, f"macOS PKG verification failed: {exc}\n")
    print(f"macOS PKG structure verified for {args.target}")


if __name__ == "__main__":
    main()

