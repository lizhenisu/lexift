"""Bounded PE resource reader. Never load a module or call an installer."""
from __future__ import annotations

import hashlib
import struct
import xml.etree.ElementTree as ET


def require(value: bool, reason: str) -> None:
    if not value:
        raise ValueError(reason)


def words(data: bytes, pos: int, count: int) -> tuple[int, ...]:
    require(0 <= pos <= len(data) - 2 * count, "truncated WORD")
    return struct.unpack_from(f"<{count}H", data, pos)


def numbers(data: bytes, pos: int, count: int) -> tuple[int, ...]:
    require(0 <= pos <= len(data) - 4 * count, "truncated DWORD")
    return struct.unpack_from(f"<{count}I", data, pos)


def aligned(value: int) -> int:
    return (value + 3) & ~3


def version_strings(data: bytes) -> list[dict[str, str]]:
    """Read VS_VERSION_INFO, not arbitrary matching strings in the image."""
    def node(pos: int, limit: int):
        size, length, kind = words(data, pos, 3)
        end = pos + size
        require(kind in (0, 1) and 8 <= size and end <= limit, "invalid version block")
        start = pos + 6
        cursor = start
        while cursor + 2 <= end and data[cursor:cursor + 2] != b"\0\0":
            cursor += 2
        require(cursor + 2 <= end and cursor - start <= 256, "invalid version key")
        key = data[start:cursor].decode("utf-16-le")
        offset = aligned(cursor + 2)
        stop = offset + length * (1 + kind)
        require(stop <= end, "truncated version value")
        return key, data[offset:stop], aligned(stop), end

    def children(pos: int, limit: int):
        while pos + 6 <= limit:
            name, value, start, end = node(pos, limit)
            yield name, value, start, end
            pos = aligned(end)

    key, fixed, first, last = node(0, len(data))
    require(key == "VS_VERSION_INFO" and len(fixed) == 52, "missing fixed version info")
    info = numbers(fixed, 0, 13)
    require(info[0] == 0xFEEF04BD and not info[7] & 1, "debug or invalid executable")
    tables = []
    for name, _, start, stop in children(first, last):
        if name != "StringFileInfo":
            continue
        for _, _, row, end in children(start, stop):
            fields = {}
            for label, value, _, _ in children(row, end):
                require(label not in fields, "duplicate version field")
                fields[label] = value.decode("utf-16-le").rstrip("\0")
            tables.append(fields)
    require(0 < len(tables) <= 16, "missing localized version table")
    return tables


def read_manifest(manifest: bytes) -> dict:
    """Read the resource bytes as embedded. Keep their digest independent of XML normalization."""
    require(b"<!DOCTYPE" not in manifest.replace(b"\0", b""), "unsupported XML entity declaration")
    parsed = ET.fromstring(manifest.rstrip(b"\0"))
    levels = [item for item in parsed.iter() if item.tag.endswith("}requestedExecutionLevel")]
    require(len(levels) == 1 and levels[0].attrib.get("level") == "asInvoker" and
            levels[0].attrib.get("uiAccess") == "false", "nonstandard elevation request")
    asm = "{urn:schemas-microsoft-com:asm.v3}"
    windows = "{http://schemas.microsoft.com/SMI/2016/WindowsSettings}"
    settings = f"{asm}application/{asm}windowsSettings/{windows}"
    return dict(
        manifest_sha256=hashlib.sha256(manifest).hexdigest(),
        per_monitor_v2=[n.text for n in parsed.findall(settings + "dpiAwareness")] == ["PerMonitorV2"],
        long_paths=[n.text for n in parsed.findall(settings + "longPathAware")] == ["true"],
    )


def pe_layout(data: bytes, setup: bool) -> tuple[list[tuple[int, int, int]], int, int]:
    require(data[:2] == b"MZ", "invalid DOS header")
    pe = numbers(data, 60, 1)[0]
    require(data[pe:pe+4] == b"PE\0\0", "missing PE signature")
    machine, count = words(data, pe + 4, 2)
    size, flags = words(data, pe + 20, 2)
    require(flags & 2 and not flags & 0x2000 and 1 <= count <= 96, "not an executable")
    opt = pe + 24
    fmt = words(data, opt, 1)[0]
    expected = (0x14C, 0x10B) if setup else (0x8664, 0x20B)
    require((machine, fmt) == expected, "unexpected setup or payload architecture")
    directory = 96 if setup else 112
    require(size >= directory + 40 and numbers(data, opt + directory - 4, 1)[0] >= 5,
            "missing PE directories")
    require(words(data, opt + 68, 1)[0] == 2, "expected Windows GUI subsystem")
    sections = []
    for i in range(count):
        addr, length, raw = numbers(data, opt + size + 40 * i + 12, 3)
        require(raw + length <= len(data), "invalid section bounds")
        sections.append((addr, raw, length))
    resource_rva, resource_size = numbers(data, opt + directory + 16, 2)
    return sections, resource_rva, resource_size


def inspect_pe(data: bytes, *, setup: bool, product: str, version: str, description: str,
               filename: str | None = None) -> dict:
    sections, resource_rva, resource_size = pe_layout(data, setup)

    def offset(rva: int, length: int) -> int:
        for address, start, total in sections:
            if 0 <= rva - address <= total - length:
                return start + rva - address
        raise ValueError("unmapped PE resource")

    require(16 <= resource_size <= 32 * 1024**2, "resource size outside bounds")
    base = offset(resource_rva, resource_size)

    def entries(relative: int) -> list[tuple[int, int]]:
        require(0 <= relative <= resource_size - 16, "resource directory outside PE")
        pos = base + relative
        length = sum(words(data, pos + 12, 2))
        require(0 < length <= 256 and relative + 16 + 8 * length <= resource_size,
                "invalid resource directory count")
        return [numbers(data, pos + 16 + 8 * i, 2) for i in range(length)]

    def resources(kind: int):
        roots = [p for tag, p in entries(0) if tag == kind]
        require(len(roots) == 1 and roots[0] & 0x80000000, "missing required PE resource")
        total = 0
        for name, child in entries(roots[0] & 0x7fffffff):
            require(child & 0x80000000, "resource tree depth")
            for language, leaf in entries(child & 0x7fffffff):
                total += 1
                require(total <= 16 and leaf <= resource_size - 16, "invalid leaf resource")
                rva, length = numbers(data, base + leaf, 2)
                require(0 < length <= 1024**2, "unexpected leaf size")
                pos = offset(rva, length)
                yield name, language, data[pos:pos + length]

    expected_fields = dict(ProductName=product, FileVersion=version, ProductVersion=version,
                           FileDescription=description)
    if filename:
        expected_fields["OriginalFilename"] = filename
    if filename == "lexift-next.exe":
        expected_fields["InternalName"] = "LexiftNext"
    helper = filename == "lexift-deploy.exe"
    if helper:
        expected_fields["InternalName"] = "LexiftDeploy"
    for _, _, block in resources(16):
        for table in version_strings(block):
            require(all(table.get(k) == v for k, v in expected_fields.items()), "PE identity mismatch")
    result = {"product": product, "version": version, "machine": "x86" if setup else "x64"}
    if filename:
        result["filename"] = filename
    # The temporary helper's build.rs declares version information only. A
    # linker-provided manifest, if present, must not request elevation. A
    # missing helper manifest must never be reported as verified asInvoker.
    if helper and not any(tag == 24 for tag, _ in entries(0)):
        return {**result, "execution_level": "manifest absent"}
    manifests = list(resources(24))
    if filename == "lexift-next.exe":
        require(len(manifests) == 1, "ambiguous application manifest")
    for name, language, manifest in manifests:
        details = read_manifest(manifest)
        if filename == "lexift-next.exe":
            result.update(details, manifest_slot=[name, language])
    return {**result, "execution_level": "asInvoker"}
