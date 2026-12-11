
import hashlib
import io
import json
from pathlib import Path
import struct
import tempfile
import unittest
import zipfile

from make_companion import build, elf_loader


def elf(loader: str, machine: int = 62, count: int = 1) -> bytes:
    data = bytearray(64 + count * 56)
    data[:7] = b"\x7fELF\x02\x01\x01"
    struct.pack_into("<HHI", data, 16, 3, machine, 1)
    if count:
        start = len(data)
        text = loader.encode("ascii") + b"\x00"
        for index in range(count):
            struct.pack_into("<IIQQQQQQ", data, 64 + 56 * index, 3, 4, start, 0, 0, len(text), len(text), 1)
        data.extend(text)
    struct.pack_into("<Q", data, 32, 64)
    struct.pack_into("<HH", data, 54, 56, count)
    return bytes(data)


class CompanionTests(unittest.TestCase):
    def test_native_loaders_and_fail_closed(self):
        self.assertEqual(elf_loader(elf("/system/bin/linker64", 183), 183), "/system/bin/linker64")
        with self.assertRaisesRegex(ValueError, "ABI"):
            elf_loader(elf("/system/bin/linker64", 183), 62)
        with self.assertRaisesRegex(ValueError, "exactly one"):
            elf_loader(elf("/system/bin/linker64", count=2), 62)
        with self.assertRaisesRegex(ValueError, "program-header"):
            elf_loader(elf("/system/bin/linker64", count=0), 62)
        with self.assertRaisesRegex(ValueError, "segment"):
            elf_loader(elf("/system/bin/linker64")[:-1], 62)

    def test_package_is_deterministic_extractable_and_reports_scope(self):
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / "synthetic-header"
            data = elf("/lib64/ld-linux-x86-64.so.2")
            binary.write_bytes(data)
            out = build(binary, "x86_64-unknown-linux-gnu")
            self.assertEqual(out, build(binary, "x86_64-unknown-linux-gnu"))
            with zipfile.ZipFile(io.BytesIO(out)) as archive:
                self.assertEqual(archive.namelist(), ["dfy-mcp-qa", "manifest.json", "README.txt"])
                self.assertEqual(archive.read("dfy-mcp-qa"), data)
                self.assertEqual((archive.getinfo("dfy-mcp-qa").external_attr >> 16) & 0o777, 0o755)
                status = json.loads(archive.read("manifest.json"))
                self.assertEqual(status["binary_sha256"], hashlib.sha256(data).hexdigest())
                self.assertFalse(status["installed_or_live_tested_by_packager"])
                self.assertEqual(status["transport"], "local_stdio")
            with self.assertRaisesRegex(ValueError, "requested OS"):
                build(binary, "x86_64-linux-android")
            binary.write_bytes(elf("/system/bin/linker64-malicious"))
            with self.assertRaisesRegex(ValueError, "requested OS"):
                build(binary, "x86_64-linux-android")


if __name__ == "__main__":
    unittest.main()

