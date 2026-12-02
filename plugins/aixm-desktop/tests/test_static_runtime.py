"""Verify the check that plugin.exe doesn't import the Visual C++ runtime."""

import contextlib
import importlib.util
import io
import struct
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
SPEC = importlib.util.spec_from_file_location("static_runtime", ROOT / "scripts/static_runtime.py")
STATIC_RUNTIME = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(STATIC_RUNTIME)


def executable(imports: list[str], delayed: list[str]) -> bytes:
    """A 64-bit PE file of one section, at address 0x1000 and file offset 0x200, importing `imports`
    and delay-loading `delayed`."""
    section = bytearray(0x200)
    # Descriptors first (each table ends with a zeroed one), then the names they point to.
    plain_at, delay_at = 0, 20 * (len(imports) + 1)
    names_at = delay_at + 32 * (len(delayed) + 1)
    for table_at, size, name_at, dlls in ((plain_at, 20, 12, imports), (delay_at, 32, 4, delayed)):
        for i, dll in enumerate(dlls):
            struct.pack_into("<I", section, table_at + size * i + name_at, 0x1000 + names_at)
            section[names_at : names_at + len(dll) + 1] = dll.encode() + b"\0"
            names_at += len(dll) + 1
    optional = bytearray(112 + 16 * 8)
    struct.pack_into("<H", optional, 0, 0x20B)
    struct.pack_into("<I", optional, 108, 16)
    struct.pack_into("<II", optional, 112 + 8 * 1, 0x1000 + plain_at, 20)
    struct.pack_into("<II", optional, 112 + 8 * 13, 0x1000 + delay_at, 32)
    header = bytearray(0x200)
    header[:2] = b"MZ"
    struct.pack_into("<I", header, 0x3C, 0x40)
    header[0x40:0x44] = b"PE\0\0"
    struct.pack_into("<HH12xHH", header, 0x44, 0x8664, 1, len(optional), 0x22)
    header[0x58 : 0x58 + len(optional)] = optional
    struct.pack_into("<8sIIII", header, 0x58 + len(optional), b".idata", 0x200, 0x1000, 0x200, 0x200)
    return bytes(header + section)


class StaticRuntimeTests(unittest.TestCase):
    def test_the_dlls_imported_and_delay_loaded_are_read(self):
        data = executable(["KERNEL32.dll", "ntdll.dll"], ["USER32.dll"])
        self.assertEqual(STATIC_RUNTIME.imported_dlls(data), ["KERNEL32.dll", "ntdll.dll", "USER32.dll"])

    def test_an_executable_importing_the_visual_cpp_runtime_fails_and_one_without_passes(self):
        for imports, delayed, code in (
            (["KERNEL32.dll"], [], 0),
            (["KERNEL32.dll", "VCRUNTIME140.dll"], [], 1),
            (["KERNEL32.dll"], ["msvcp140.dll"], 1),
        ):
            with tempfile.TemporaryDirectory() as folder:
                path = Path(folder) / "plugin.exe"
                path.write_bytes(executable(imports, delayed))
                with (
                    patch.object(STATIC_RUNTIME.sys, "argv", ["static_runtime.py", str(path)]),
                    contextlib.redirect_stdout(io.StringIO()),
                    contextlib.redirect_stderr(io.StringIO()) as said,
                ):
                    self.assertEqual(STATIC_RUNTIME.main(), code, imports + delayed)
                self.assertEqual("Visual C++ Redistributable" in said.getvalue(), code == 1)

    def test_a_file_that_isnt_an_executable_is_an_error(self):
        with self.assertRaisesRegex(ValueError, "no MZ header"):
            STATIC_RUNTIME.imported_dlls(b"\x7fELF")


if __name__ == "__main__":
    unittest.main()
