#!/usr/bin/env python3
# SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
"""Verify Android 16 KiB alignment of Dafeiyu's native APK payload without installing it."""
import argparse
import re
import struct
from pathlib import Path
from zipfile import ZIP_STORED, BadZipFile, ZipFile

PAGE = 1 << 14
REQUIRED = {"arm64-v8a": 183, "x86_64": 62}
LOCAL_HEADER = struct.Struct("<IHHHHHIIIHH")
LOAD_HEADER = struct.Struct("<IIQQQQQQ")

def require(condition, message):
    if not condition:
        raise ValueError(message)

def check_elf(bundle, info, machine):
    with bundle.open(info) as stream:
        header = stream.read(64)
        require(len(header) == 64 and header[:7] == b"\x7fELF\x02\x01\x01",
                f"{info.filename}: expected little-endian ELF64")
        e_type, e_machine, version = struct.unpack_from("<HHI", header, 16)
        require(e_type == 3 and e_machine == machine and version == 1,
                f"{info.filename}: architecture or ELF type mismatch")
        start = struct.unpack_from("<Q", header, 32)[0]
        stride, count = struct.unpack_from("<HH", header, 54)
        require(stride == LOAD_HEADER.size and 0 < count < 4096
                and 64 <= start <= info.file_size - count * stride,
                f"{info.filename}: invalid ELF program-header table")
        stream.seek(start)
        loads = 0
        for _ in range(count):
            kind, _, offset, addr, _, size, mem_size, align = LOAD_HEADER.unpack(
                stream.read(stride)
            )
            if kind != 1:  # PT_LOAD
                continue
            loads += 1
            require(size <= mem_size and offset + size <= info.file_size,
                    f"{info.filename}: invalid PT_LOAD file bounds")
            require(align >= PAGE and align & (align - 1) == 0
                    and offset % PAGE == addr % PAGE,
                    f"{info.filename}: PT_LOAD is not 16 KiB aligned")
        require(loads > 0, f"{info.filename}: no PT_LOAD records")

def verify(apk):
    required = {f"lib/{abi}/libdfy_android.so" for abi in REQUIRED}
    with apk.open("rb") as raw, ZipFile(apk) as bundle:
        native = set()
        for info in bundle.infolist():
            match = re.fullmatch(r"lib/([^/]+)/[^/]+\.so", info.filename)
            if not match:
                continue
            abi = match.group(1)
            require(abi in REQUIRED, f"{info.filename}: unexpected packaged ABI")
            require(info.filename not in native, f"{info.filename}: duplicate native member")
            native.add(info.filename)
            if info.compress_type == ZIP_STORED:
                raw.seek(info.header_offset)
                h = LOCAL_HEADER.unpack(raw.read(LOCAL_HEADER.size))
                require(h[0] == 0x04034B50 and h[3] == ZIP_STORED,
                        f"{info.filename}: bad ZIP local header")
                data_offset = info.header_offset + LOCAL_HEADER.size + h[-2] + h[-1]
                require(data_offset % PAGE == 0,
                        f"{info.filename}: APK native data is not 16 KiB ZIP-aligned")
            check_elf(bundle, info, REQUIRED[abi])
        require(required <= native, f"missing native members: {sorted(required - native)}")

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("apk", type=Path)
    args = parser.parse_args()
    try:
        verify(args.apk)
    except (ValueError, OSError, EOFError, BadZipFile, struct.error, RuntimeError) as exc:
        parser.exit(1, f"{args.apk}: {exc}\n")
    print(f"16 KiB native APK verification passed: {args.apk.name}")

if __name__ == "__main__":
    main()
