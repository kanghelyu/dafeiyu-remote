
#!/usr/bin/env python3
# SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
"""Package one trusted local Dafeiyu MCP companion; never install or run it."""

from __future__ import annotations

import argparse
import hashlib
import io
import json
from pathlib import Path
import stat
import struct
import sys
import zipfile

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from native_binary import TARGETS, validate_binary

ELF_LOADERS = {
    "x86_64-unknown-linux-gnu": (62, "/lib64/ld-linux-x86-64.so.2"),
    "aarch64-unknown-linux-gnu": (183, "/lib/ld-linux-aarch64.so.1"),
    "x86_64-linux-android": (62, "/system/bin/linker64"),
    "aarch64-linux-android": (183, "/system/bin/linker64"),
}
COMPANION_TARGETS = frozenset(TARGETS) | frozenset(ELF_LOADERS)
MAX_BINARY = 64 * 1024 * 1024
TOOLS = ["qa_service_status", "qa_platform_contract", "qa_validate_revocation"]
RESOURCES = ["dafeiyu://qa/service", "dafeiyu://qa/platforms"]


def elf_loader(data: bytes, machine: int) -> str:
    if len(data) < 64 or not data.startswith(b"\x7fELF\x02\x01\x01"):
        raise ValueError("not a little-endian ELF64 image")
    kind, found_machine, version = struct.unpack_from("<HHI", data, 16)
    if kind not in (2, 3) or found_machine != machine or version != 1:
        raise ValueError("ELF executable or ABI does not match the requested target")
    phoff = struct.unpack_from("<Q", data, 32)[0]
    entsize, count = struct.unpack_from("<HH", data, 54)
    if entsize != 56 or not 1 <= count <= 128 or phoff < 64 or phoff + 56 * count > len(data):
        raise ValueError("invalid ELF program-header table")
    loaders = []
    for index in range(count):
        typ, _, off, _, _, size, _, _ = struct.unpack_from("<IIQQQQQQ", data, phoff + 56 * index)
        if typ != 3:
            continue
        if not 2 <= size <= 256 or off + size > len(data):
            raise ValueError("invalid ELF interpreter segment")
        raw = data[off:off+size]
        if raw[-1:] != b"\x00" or b"\x00" in raw[:-1]:
            raise ValueError("invalid ELF interpreter encoding")
        loaders.append(raw[:-1].decode("ascii"))
    if len(loaders) != 1:
        raise ValueError("requires exactly one ELF interpreter; static images are ambiguous")
    return loaders[0]


def require_binary(path: Path) -> bytes:
    if path.is_symlink() or not stat.S_ISREG(path.stat().st_mode):
        raise ValueError("trusted input must be a regular non-symlink binary")
    with path.open("rb") as file:
        data = file.read(MAX_BINARY + 1)
    if not data or len(data) > MAX_BINARY:
        raise ValueError("invalid companion binary size")
    return data


def image_evidence(binary: Path, target: str, data: bytes) -> dict[str, str]:
    if target in ELF_LOADERS:
        machine, expected = ELF_LOADERS[target]
        loader = elf_loader(data, machine)
        allowed = {expected}
        if target.endswith("-android"):
            allowed.add("/apex/com.android.runtime/bin/linker64")
        if loader not in allowed:
            raise ValueError("ELF interpreter does not match the requested OS")
        return {"format": "ELF64", "interpreter": loader}
    validate_binary(binary, target)
    if require_binary(binary) != data:
        raise ValueError("input changed during validation")
    return {"format": "PE32+" if "windows" in target else "thin Mach-O 64"}


def build(binary: Path, target: str) -> bytes:
    if target not in COMPANION_TARGETS:
        raise ValueError("unsupported companion target")
    data = require_binary(binary)
    metadata = image_evidence(binary, target, data)
    binary_name = "dfy-mcp-qa.exe" if "windows" in target else "dfy-mcp-qa"
    record = {
        "schema": "dafeiyu.mcp-companion.v1",
        "target": target,
        "binary": binary_name,
        "binary_bytes": len(data),
        "binary_sha256": hashlib.sha256(data).hexdigest(),
        "binary_header_validation": metadata,
        "transport": "local_stdio",
        "scope": "synthetic_qa_only",
        "tools": TOOLS,
        "resources": RESOURCES,
        "installed_or_live_tested_by_packager": False,
    }
    note = (
        "Dafeiyu synthetic QA companion\n\n"
        "Extract to a separate folder and check the manifest SHA-256. Desktop: point\n"
        "an MCP client's stdio command at the absolute path of the extracted binary.\n"
        "Android: run the matching companion only in a developer-controlled, user-\n"
        "approved test environment with a stdio bridge. This is not an APK component.\n"
        "No service installation, sockets, credentials, file tools, or device controls.\n"
    ).encode()
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", compression=zipfile.ZIP_STORED) as package:
        manifest = (json.dumps(record, indent=2, sort_keys=True) + "\n").encode()
        for name, value, mode in (
            (binary_name, data, 0o755),
            ("manifest.json", manifest, 0o644),
            ("README.txt", note, 0o644),
        ):
            info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.external_attr = (stat.S_IFREG | mode) << 16
            package.writestr(info, value)
    return out.getvalue()


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--target", choices=sorted(COMPANION_TARGETS), required=True)
    p.add_argument("--output-dir", type=Path, help="Existing separate folder; omit to validate only")
    args = p.parse_args()
    try:
        archive = build(args.binary, args.target)
        if args.output_dir is not None:
            name = f"dfy-mcp-qa-{args.target}.zip"
            dest = args.output_dir / name
            with dest.open("xb") as stream:
                stream.write(archive)
            print(dest)
        print(f"bytes={len(archive)} sha256={hashlib.sha256(archive).hexdigest()}")
    except (OSError, ValueError, struct.error) as exc:
        p.exit(1, f"portable MCP companion: {exc}\n")


if __name__ == "__main__":
    main()

