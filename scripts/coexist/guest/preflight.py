"""Read-only, offline Lexift setup identification. Python 3.12+, run with -I -B."""
from __future__ import annotations

import argparse
import hashlib
import json
import lzma
import os
from pathlib import Path
import re
import stat
import sys
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parent))
from pe_resource import inspect_pe, numbers, require

TAG = "v0.0.1-rc.18"
TAG_OBJECT = "bd6cc05123ccfec7a5655e8cbd9ed8c6e1175b7e"
COMMIT = "93921edddc2544df453bd962f0b83ef42eb09f45"
LEGACY_STUB = "0.0.1-rc.14"
LEGACY_SETUP = "Lexift-0.0.1-rc.18-windows-x86_64-setup.exe"
LEGACY_SHA = "711a19d9f8770a9c4c83baebb428782572c052dd736467f03d50250eac169de9"
LEGACY_EXE = "d0cf2dc847f99f1648ac6f0f444460ed6c49fe22de8d345735d88fbdc6557b60"
SUMS_SHA = "4a124d6f4e24e52daae003d0acf4c5ec83a6c9ea7c0ffe330cb2757e7875d097"
PORTABLE_SHA = "04611f26165e8b0e2b2daf4bcc9c54579b7e5d995e8789e52b2d0f9d3fe6061c"
UNINSTALL = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\"
MAX_FILE = 96 * 1024**2
MAX_UNPACKED = 192 * 1024**2


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def read(path: Path, limit: int = MAX_FILE) -> bytes:
    """Refuse device/UNC, alternate streams and links. No recursive scans."""
    require(path.is_absolute() and re.fullmatch("[a-zA-Z]:", path.drive) and
            all(part != ".." and ":" not in part for part in path.parts[1:]),
            "supply absolute paths on local Windows media")
    for part in [*reversed(path.parents), path]:
        metadata = part.lstat()
        require(not metadata.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT, "linked path")
    require(stat.S_ISREG(metadata.st_mode) and 0 < metadata.st_size <= limit, "unexpected file size")
    with path.open("rb") as stream:
        require(os.path.samestat(metadata, os.fstat(stream.fileno())), "input identity changed")
        data = stream.read(metadata.st_size + 1)
        require(len(data) == metadata.st_size, "input changed")
    return data


def unpack(data: bytes, *, legacy: bool) -> tuple[bytes, list[bytes]]:
    """Read these two NSIS solid stream variants in RAM. No extraction to disk."""
    offset = data.find(b"\xef\xbe\xad\xdeNullsoftInst") - 4
    require(0 < offset <= 4 * 1024**2 and offset % 512 == 0, "invalid NSIS offset")
    header_len, archive_len = numbers(data, offset + 20, 2)
    end = offset + archive_len
    require(28 < archive_len and end == len(data) and header_len <= 4 * 1024**2,
            "unexpected NSIS extent")
    require(zlib.crc32(data[512:end - 4]) == numbers(data, end - 4, 1)[0], "NSIS CRC mismatch")
    stream = data[offset + 28:end - 4]
    if legacy:
        require(stream[:5] == b"\x5d\0\0\x80\0", "unexpected legacy compression")
        decoder = lzma.LZMADecompressor(format=lzma.FORMAT_RAW, filters=[
            dict(id=lzma.FILTER_LZMA1, lc=3, lp=0, pb=2, dict_size=8 * 1024**2)])
        raw = decoder.decompress(stream[5:], max_length=MAX_UNPACKED)
    else:
        decoder = zlib.decompressobj(-15)
        raw = decoder.decompress(stream, MAX_UNPACKED)
    require(decoder.eof and not decoder.unused_data and len(raw) < MAX_UNPACKED,
            "truncated or oversized NSIS stream")
    pos, records = 0, []
    while pos < len(raw):
        length = numbers(raw, pos, 1)[0]
        pos += 4
        require(pos + length <= len(raw) and len(records) < 128, "invalid NSIS record")
        records.append(raw[pos:pos + length])
        pos += length
    require(len(records) >= 2 and len(records[0]) == header_len, "NSIS header length mismatch")
    return records[0], records[1:]


def has(header: bytes, token: str) -> bool:
    return (token + "\0").encode("utf-16-le") in header


def payload(blocks: list[bytes], expected: str) -> bytes:
    matches = [value for value in blocks if sha(value) == expected.lower()]
    require(len(matches) == 1, "missing, duplicate or altered payload")
    return matches[0]


def legacy_info(path: Path) -> dict:
    require(path.name == LEGACY_SETUP, "unexpected old package filename")
    manifest = read(path.with_name("SHA256SUMS.txt"), 4096)
    require(sha(manifest) == SUMS_SHA, "old checksum document changed")
    expected = [f"{LEGACY_SHA}  {LEGACY_SETUP}",
                f"{PORTABLE_SHA}  Lexift-0.0.1-rc.18-windows-x86_64-portable.zip"]
    require(manifest.decode("ascii").splitlines() == expected, "wrong checksum entries")
    setup = read(path)
    require(sha(setup) == LEGACY_SHA, "old public asset mismatch")
    stub = inspect_pe(setup, setup=True, product="Lexift", version=LEGACY_STUB,
                      description="A fast native desktop translator for Windows")
    header, blocks = unpack(setup, legacy=True)
    require(all(has(header, key) for key in ("com.lexift.app", UNINSTALL + "Lexift",
                                             "lexift.exe", LEGACY_STUB, r"Software\Lexift\Lexift"))
            and not has(header, "com.lexift.next"), "unexpected old NSIS identity")
    application = payload(blocks, LEGACY_EXE)
    app = inspect_pe(application, setup=False, product="Lexift", version=TAG[1:],
                     description="Lexift — Translate Everywhere", filename="lexift.exe")
    return {"tag": TAG, "tag_object": TAG_OBJECT, "commit": COMMIT, "product": "com.lexift.app",
            "setup": stub, "app": app, "setup_sha256": LEGACY_SHA, "binary_sha256": LEGACY_EXE,
            "warning": "Known public rc.18 package has rc.14 installer metadata."}


def version_key(value: str) -> tuple[int, ...]:
    match = re.fullmatch(r"(\d{1,5})\.(\d{1,5})\.(\d{1,5})(?:-(alpha|beta|rc)\.(\d{1,5}))?", value)
    require(match is not None, "invalid Next version")
    return (*[int(n) for n in match.groups()[:3]], ("alpha", "beta", "rc", None).index(match[4]),
            int(match[5] or 0))


def unique_fields(pairs: list[tuple[str, object]]) -> dict:
    obj = dict(pairs)
    require(len(pairs) == len(obj), "duplicate manifest fields")
    return obj


def next_info(path: Path, trusted_sha: str, role: str) -> dict:
    require(re.fullmatch("[a-fA-F0-9]{64}", trusted_sha), "missing trusted Next setup hash")
    require(re.fullmatch(r"Lexift-Next-[a-z0-9.-]+-windows-x86_64-setup\.exe", path.name),
            "expected release NSIS setup, not a proof binary")
    setup = read(path)
    digest = sha(setup)
    require(digest == trusted_sha.lower(), "Next setup differs from trusted build record")
    receipt = read(path.with_suffix(".exe.sha256"), 4096).decode("ascii").splitlines()
    require(receipt == [f"{digest.upper()}  {path.name}"], "unexpected Next SHA256 receipt")
    spec = json.loads(read(path.with_suffix(".exe.json"), 65536), object_pairs_hook=unique_fields)
    version = spec["version"]
    version_key(version)
    require(path.name == f"Lexift-Next-{version}-windows-x86_64-setup.exe"
            and spec["setup_sha256"].lower() == digest and spec["payload"] == role
            and spec["product"] == "com.lexift.next" and spec["install_mode"] == "current-user"
            and spec["target"] == "x86_64-pc-windows-msvc", "unexpected Next package manifest")
    stub = inspect_pe(setup, setup=True, product="Lexift Next", version=version,
                      description="Lexift Next Setup")
    header, blocks = unpack(setup, legacy=False)
    require(all(has(header, key) for key in ("com.lexift.next", "InstallId", UNINSTALL + "LexiftNext",
                                             "lexift-next.exe", version)) and not has(header, "com.lexift.app"),
            "unexpected Next NSIS identity")
    product = payload(blocks, spec["binary_sha256"])
    app = inspect_pe(product, setup=False, product="Lexift Next", version=version,
                     description="Lexift Next", filename="lexift-next.exe")
    require(all(token not in product for token in (b"missing test profile", b"--test-fail-host",
                                                   b"LEXIFT_TEST_CLIPBOARD_NONCE")),
            "unexpected test build")
    for key in ("deploy_sha256", "license_sha256", "notices_sha256"):
        payload(blocks, spec[key])
    return {"product": spec["product"], "role": role, "setup": stub, "app": app,
            "setup_sha256": digest, "binary_sha256": sha(product), "deployment_files_match": True}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--old", type=Path, required=True)
    parser.add_argument("--next", type=Path, required=True)
    parser.add_argument("--next-sha256", required=True)
    parser.add_argument("--previous", type=Path)
    parser.add_argument("--previous-sha256")
    args = parser.parse_args()
    require(bool(args.previous) == bool(args.previous_sha256), "incomplete upgrade pair")
    old = legacy_info(args.old)
    current = next_info(args.next, args.next_sha256, "current")
    previous = None
    if args.previous:
        previous = next_info(args.previous, args.previous_sha256, "previous")
        require(version_key(previous["app"]["version"]) < version_key(current["app"]["version"]),
                "invalid upgrade order")
    print(json.dumps({"scope": "read-only artifacts", "expected_payloads": True,
                      "guest_isolation_checked": False, "installation_tested": False,
                      "signature_trust_tested": False, "legacy": old, "next": current,
                      "upgrade_fixture": previous}, indent=2))


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        # Do not emit file paths, XML, installer data or user-supplied option values.
        reason = str(error) if type(error) is ValueError and re.fullmatch(r"[a-zA-Z0-9 _.+-]{1,95}", str(error)) \
            else type(error).__name__
        print(json.dumps({"scope": "read-only artifacts", "expected_payloads": False, "reason": reason}))
        raise SystemExit(1) from None
