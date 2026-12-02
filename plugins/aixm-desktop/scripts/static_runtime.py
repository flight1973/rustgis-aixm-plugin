"""Check that a Windows executable doesn't need the Visual C++ Redistributable.

AIXM (Desktop)'s plugin.exe links the C runtime statically (`+crt-static`), so it runs on a
computer without vcruntime140.dll. This reads the DLLs the executable imports from its PE import
tables (the plain and the delay-loaded ones) and fails when one is the Visual C++ runtime
(vcruntime*.dll, msvcp*.dll). It needs nothing beyond Python's standard library.

    python plugins/aixm-desktop/scripts/static_runtime.py target/release/plugin.exe
"""

import re
import struct
import sys
from pathlib import Path

# The Visual C++ Redistributable's DLLs, as an import names them (any case).
RUNTIME = re.compile(r"^(vcruntime|msvcp)\d.*\.dll$", re.IGNORECASE)


def imported_dlls(data: bytes) -> list[str]:
    """The DLLs a PE file imports, plainly or delay-loaded, in the order its tables give them."""
    if data[:2] != b"MZ":
        raise ValueError("not a Windows executable (no MZ header)")
    (pe,) = struct.unpack_from("<I", data, 0x3C)
    if data[pe : pe + 4] != b"PE\0\0":
        raise ValueError("not a Windows executable (no PE signature)")
    sections, optional_size = struct.unpack_from("<H12xH", data, pe + 6)
    optional = pe + 24
    (magic,) = struct.unpack_from("<H", data, optional)
    directories = optional + {0x10B: 96, 0x20B: 112}.get(magic, -1)
    if directories < optional:
        raise ValueError(f"unknown optional header magic {magic:#x}")
    (count,) = struct.unpack_from("<I", data, directories - 4)
    table = optional + optional_size
    # Each section: its size and address in memory, and its size and place in the file.
    spans = [struct.unpack_from("<8xIIII", data, table + 40 * i) for i in range(sections)]

    def offset(rva: int) -> int:
        """Where a relative virtual address is in the file."""
        for virtual_size, address, raw_size, raw in spans:
            if address <= rva < address + max(virtual_size, raw_size):
                return raw + rva - address
        raise ValueError(f"address {rva:#x} is in no section")

    def name(rva: int) -> str:
        start = offset(rva)
        return data[start : data.index(b"\0", start)].decode("ascii", "replace")

    dlls = []
    # The import table (directory 1, descriptors of 20 bytes, the name at 12) and the delay-load
    # one (directory 13, descriptors of 32 bytes, the name at 4); each ends with a zeroed descriptor.
    for index, size, name_at in ((1, 20, 12), (13, 32, 4)):
        if index >= count:
            continue
        rva, _ = struct.unpack_from("<II", data, directories + 8 * index)
        if rva == 0:
            continue
        at = offset(rva)
        while any(data[at : at + size]):
            (name_rva,) = struct.unpack_from("<I", data, at + name_at)
            dlls.append(name(name_rva))
            at += size
    return dlls


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    path = Path(sys.argv[1])
    try:
        dlls = imported_dlls(path.read_bytes())
    except (OSError, ValueError, struct.error) as error:
        print(f"error: {path}: {error}", file=sys.stderr)
        return 1
    print(f"{path} imports: {', '.join(dlls) or '(nothing)'}")
    runtime = [d for d in dlls if RUNTIME.match(d)]
    if runtime:
        print(
            f"error: {path} needs the Visual C++ Redistributable ({', '.join(runtime)}): build it with "
            "-C target-feature=+crt-static",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
