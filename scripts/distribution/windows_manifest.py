"""Verify the one allowed post-link change on the unsigned staging copy.

Both inputs are local build artifacts. Never load executable code. Limit the
parser to MSVC x64 GUI images with numeric resource names and the app's
embedded GPUI manifest. Fail closed on different layouts.
"""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys
import xml.etree.ElementTree as ET

sys.path.insert(0, str(Path(__file__).resolve().parent))
from graph import AuditError, require, sha

MANIFEST = (24, 1, 1033)
WIN_2016 = "{http://schemas.microsoft.com/SMI/2016/WindowsSettings}"
ASM = "{urn:schemas-microsoft-com:asm.v3}"
COMPAT = "{urn:schemas-microsoft-com:compatibility.v1}"
COMMON = "{urn:schemas-microsoft-com:asm.v1}"
LIMIT = 256 * 1024 * 1024


def tree_key(node: ET.Element):
    # mt.exe may reorder equivalent top-level elements or change prefixes.
    require(not (node.tail or "").strip(), "Unexpected manifest element tail")
    return (node.tag, tuple(sorted(node.attrib.items())), (node.text or "").strip(),
            tuple(sorted(tree_key(child) for child in node)))


def manifest_key(blob: bytes, *, required: bool):
    require(0 < len(blob) <= 16_384 and b"<!DOCTYPE" not in blob.upper() and
            b"<!ENTITY" not in blob.upper(), "Unsupported manifest")
    xml = ET.fromstring(blob.decode("utf-8-sig"))
    require(xml.tag == COMMON + "assembly" and xml.get("manifestVersion") == "1.0",
            "Unexpected assembly")
    level = xml.findall(f"{ASM}trustInfo/{ASM}security/{ASM}requestedPrivileges/{ASM}requestedExecutionLevel")
    require(len(level) == 1 and level[0].attrib == {"level": "asInvoker", "uiAccess": "false"},
            "Execution level must remain asInvoker")
    settings = xml.findall(f"{ASM}application/{ASM}windowsSettings")
    require(len(settings) == 1, "One Windows settings section required")
    settings = settings[0]
    for key, value in [(WIN_2016 + "dpiAwareness", "PerMonitorV2"),
                       ("{http://schemas.microsoft.com/SMI/2005/WindowsSettings}dpiAware", "true/pm"),
                       ("{http://schemas.microsoft.com/SMI/2020/WindowsSettings}heapType", "SegmentHeap")]:
        found = settings.findall(key)
        require(len(found) == 1 and found[0].text == value, "Missing Windows process setting")
    aware = settings.findall(WIN_2016 + "longPathAware")
    require(len(aware) == 1 if required else len(aware) <= 1, "Long path opt-in missing or duplicated")
    if aware:
        require(aware[0].text == "true" and not aware[0].attrib and not len(aware[0]),
                "Invalid long path declaration")
        settings.remove(aware[0])
    common = xml.findall(f"{COMMON}dependency/{COMMON}dependentAssembly/{COMMON}assemblyIdentity")
    require(any(n.get("name") == "Microsoft.Windows.Common-Controls" and
                n.get("version") == "6.0.0.0" for n in common), "Missing Windows controls")
    supported = xml.findall(f"{COMPAT}compatibility/{COMPAT}application/{COMPAT}supportedOS")
    require(any(n.get("Id") == "{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}" for n in supported),
            "Missing Windows compatibility setting")
    return tree_key(xml)


def resources(blob: memoryview, rva: int):
    rows = {}
    extent = 0
    visited = set()

    def read(fmt, pos):
        require(0 <= pos <= len(blob) - struct.calcsize("<" + fmt), "Invalid resource offset")
        return struct.unpack_from("<" + fmt, blob, pos)

    def visit(offset, prefix):
        nonlocal extent
        require(offset not in visited and len(visited) < 512, "Repeated resource directory")
        visited.add(offset)
        named, count = read("HH", offset + 12)
        require(named == 0 and 0 < count <= 128, "Unsupported resource names")
        for i in range(count):
            rid, link = read("II", offset + 16 + i * 8)
            key = prefix + (rid,)
            require(rid < 65536, "Non-numeric resource")
            if len(key) < 3:
                require(link & 0x80000000, "Missing resource child")
                visit(link & 0x7fffffff, key)
                continue
            require(link < 0x80000000 and key not in rows and len(rows) < 256,
                    "Unexpected resource depth or duplicate")
            start, size, _code_page, reserved = read("IIII", link)
            at = start - rva
            require(reserved == 0 and 0 <= at and 0 < size <= len(blob)-at, "Invalid resource extent")
            extent += size
            require(extent <= len(blob), "Total payload exceeds resource section")
            rows[key] = bytes(blob[at:at+size])
    visit(0, ())
    require(MANIFEST in rows and {n[0] for n in rows} == {3, 14, 16, 24} and
            sum(key[0] == 24 for key in rows) == 1, "Unexpected resource types")
    return rows


def image_key(data: bytes):
    def number(fmt, pos):
        return struct.unpack_from("<" + fmt, data, pos)[0]

    require(data[:2] == b"MZ" and len(data) <= LIMIT, "Expected a bounded executable")
    pe = number("I", 60)
    require(data[pe:pe+4] == b"PE\0\0" and number("H", pe+4) == 0x8664, "Expected a PE32+ x64 image")
    opt = pe + 24
    count = number("H", pe+6)
    table = opt + number("H", pe+20)
    size = number("I", opt+60)
    require(1 <= count <= 96 and number("H", opt) == 0x20b and number("H", opt+68) == 2 and
            number("I", opt+108) >= 16 and opt+240 <= table and table+40*count <= size <= len(data),
            "Unexpected PE image layout")
    require(number("Q", opt+112+4*8) == 0, "Only unsigned images may be staged")
    rva, length = struct.unpack_from("<II", data, opt+112+2*8)
    header = bytearray(data[:size])
    # The SDK recalculates initialized-data size, checksum and resource extent.
    for at in (opt+8, opt+64, opt+132):
        header[at:at+4] = bytes(4)
    end = size
    entries = None
    hashes = []
    for i in range(count):
        offset = table + i*40
        name, virtual, base, raw, start = struct.unpack_from("<8sIIII", data, offset)
        if raw == 0:
            continue
        require(start == end and start + raw <= len(data), "Overlapping or unaccounted section")
        end += raw
        section = memoryview(data)[start:end]
        if name.rstrip(b"\0") == b".rsrc":
            require(entries is None and base == rva and length == virtual and
                    0 < length <= min(raw, 2 * 1024 * 1024), "Unexpected resource layout")
            entries = resources(section[:length], rva)
            header[offset+8:offset+12] = bytes(4)
            header[offset+16:offset+20] = bytes(4)
        else:
            hashes.append(hashlib.sha256(section).digest())
        # Later raw pointers can move when resources cross an alignment boundary.
        header[offset+20:offset+24] = bytes(4)
    require(entries and end == len(data), "Missing resources or appended content")
    manifest = entries.pop(MANIFEST)
    return (header, hashes, entries), manifest


def verify(original: bytes, packaged: bytes):
    old, before = image_key(original)
    new, after = image_key(packaged)
    require(old == new, "Post-link change outside the application manifest")
    require(manifest_key(before, required=False) == manifest_key(after, required=True),
            "Unexpected application manifest change")
    return {
        "cargo_sha256": sha(original).upper(), "binary_sha256": sha(packaged).upper(),
        "original_manifest_sha256": sha(before).upper(), "manifest_sha256": sha(after).upper(),
        "dpi": "PerMonitorV2", "long_paths": True, "execution_level": "asInvoker",
        "ui_access": False, "unchanged_sections": len(old[1]), "unchanged_resources": len(old[2]),
    }


def main():
    args = argparse.ArgumentParser()
    args.add_argument("original", type=Path)
    args.add_argument("packaged", type=Path)
    args.add_argument("expected")
    parsed = args.parse_args()
    try:
        for item in (parsed.original, parsed.packaged):
            require(item.is_file() and not item.is_symlink() and item.stat().st_size <= LIMIT,
                    "Expected a local PE file")
        require(not parsed.original.samefile(parsed.packaged), "Separate staging file required")
        info = verify(parsed.original.read_bytes(), parsed.packaged.read_bytes())
        require(info["cargo_sha256"] == parsed.expected.upper(), "Original image changed during staging")
        print(json.dumps(info, sort_keys=True))
    except (AuditError, ET.ParseError, OSError, ValueError, struct.error):
        print("Windows manifest verification failed", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
