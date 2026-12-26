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
from pe_resource import inspect_pe, numbers, pe_layout, require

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
PAYLOAD_FIELDS = ("binary_sha256", "deploy_sha256", "license_sha256", "notices_sha256")
COMPOSITION = ("cargo_binary_sha256", "application_manifest_sha256", "mt_sha256")
# Exact combinations from the original M7 package record and the installation
# guard. Later builds with the same semver must carry the composed manifest.
M7 = {
    ("current", "0.1.0-alpha.1", "80809D4BF290A880B99B90854A24CCDCFB6701742D34DF157E5BDD521A8A455D",
     "A3CA77AA387AEEC06FE2D6A1A052E549D629FCD249A4D8CAB62ED0C49694B87F"):
        "F3AA070C605090A48105288D7F73136E66B24B3FBFC4FBD93FC1C42836B875D9",
    ("previous", "0.1.0-alpha.0", "8E2E06E801A54EDBDA883F5D224EC8B9E5EFE60A9C728351E373E41691A27D8A",
     "5867DD16716302913AB835E169867492173781D3F0EFE23DEDE13ECE62962124"):
        "AA7FF3AEF274A39B603BE5975308577D993D4F623DF1757DAA5444326E6FF1E0",
}
LICENSE_LF_SHA = "3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986"


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def drive_target(drive: str) -> str:
    """Resolve the DOS device name locally before any access to the medium."""
    import ctypes
    from ctypes import wintypes
    query = ctypes.WinDLL("kernel32", use_last_error=True).QueryDosDeviceW
    query.argtypes = (wintypes.LPCWSTR, wintypes.LPWSTR, wintypes.DWORD)
    query.restype = wintypes.DWORD
    value = ctypes.create_unicode_buffer(4096)
    require(query(drive, value, len(value)), "unrecognized drive mapping")
    return value.value


def validate_path(path: Path) -> None:
    require(path.is_absolute() and re.fullmatch("[a-zA-Z]:", path.drive) and
            all(part not in (".", "..") and not part.endswith((" ", ".")) and
                not re.search(r'[<>:"|?*\x00-\x1f]', part) and
                not re.fullmatch(r"CON|AUX|PRN|NUL|(?:COM|LPT)[1-9¹²³]", part.split(".")[0].strip(), re.I)
                for part in path.parts[1:]), "supply absolute paths on local Windows media")
    require(re.fullmatch(r"\\Device\\(?:HarddiskVolume|CdRom)[0-9]+", drive_target(path.drive), re.I),
            "mapped drive or unknown volume")


def read(path: Path, limit: int = MAX_FILE) -> bytes:
    """Refuse device/UNC, alternate streams and links. No recursive scans."""
    validate_path(path)
    for part in [*reversed(path.parents), path]:
        metadata = part.lstat()
        require(not metadata.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT, "linked path")
    require(stat.S_ISREG(metadata.st_mode) and 0 < metadata.st_size <= limit, "unexpected file size")
    with path.open("rb") as stream:
        require(os.path.samestat(metadata, os.fstat(stream.fileno())), "input identity changed")
        data = stream.read(metadata.st_size + 1)
        require(len(data) == metadata.st_size, "input changed")
        for after in (os.fstat(stream.fileno()), path.lstat()):
            require(os.path.samestat(metadata, after) and after.st_size == len(data)
                    and after.st_mtime_ns == metadata.st_mtime_ns, "input changed during read")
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
    match = re.fullmatch(r"(\d{1,5})\.(\d{1,5})\.(\d{1,5})(?:-(alpha|beta|rc)\.(\d{1,5}))?", value, re.ASCII)
    require(match is not None, "invalid Next version")
    require(all(str(int(n)) == n and int(n) <= 65535 for n in (*match.groups()[:3], match[5] or "0")),
            "noncanonical Next version")
    return (*[int(n) for n in match.groups()[:3]], ("alpha", "beta", "rc", None).index(match[4]),
            int(match[5] or 0))


def unique_fields(pairs: list[tuple[str, object]]) -> dict:
    obj = dict(pairs)
    require(len(pairs) == len(obj), "duplicate manifest fields")
    return obj


def check_manifest(spec: dict, digest: str, role: str) -> bool:
    """Distinguish the two archived pre-composition records from rebuilds."""
    version = spec["version"]
    version_key(version)
    require(spec["setup_sha256"] == digest.upper() and spec["payload"] == role
            and spec["product"] == "com.lexift.next" and spec["install_mode"] == "current-user"
            and spec["target"] == "x86_64-pc-windows-msvc", "unexpected Next package manifest")
    key = role, version, spec["setup_sha256"], spec["binary_sha256"]
    archived = key in M7
    if archived:
        require(spec["deploy_sha256"] == M7[key], "unexpected M7 helper digest")
    if not archived or "signing" in spec:
        require(spec.get("signing") == "NotSigned", "unsupported signing claim")
    fields = [*PAYLOAD_FIELDS]
    if not archived or "nsis_sha256" in spec:
        fields.append("nsis_sha256")
    if not archived or any(key in spec for key in COMPOSITION):
        fields.extend(COMPOSITION)
    for key in fields:
        require(isinstance(spec.get(key), str) and re.fullmatch("[A-F0-9]{64}", spec[key]),
                "invalid or missing package digest")
    require(len({spec[key] for key in PAYLOAD_FIELDS}) == len(PAYLOAD_FIELDS),
            "different payload roles share one digest")
    return archived


def check_helper(spec: dict, data: bytes) -> dict:
    key = spec["payload"], spec["version"], spec["setup_sha256"], spec["binary_sha256"]
    if key in M7:
        # These two immutable archives predate deployment version resources.
        # The pinned NSIS, application and helper identities must all agree.
        require(sha(data).upper() == M7[key] == spec["deploy_sha256"], "unexpected M7 helper digest")
        _, rva, size = pe_layout(data, False)
        require(rva == size == 0, "unexpected archived helper resources")
        return {"machine": "x64", "version": None, "execution_level": "manifest absent",
                "identity": "pinned M7 helper digest", "version_resource": False}
    return inspect_pe(data, setup=False, product="Lexift Next", version=spec["version"],
                      description="Lexift Next Deployment Helper", filename="lexift-deploy.exe")


def check_contents(spec: dict, blocks: list[bytes], archived: bool) -> tuple[dict, dict]:
    version = spec["version"]
    product = payload(blocks, spec["binary_sha256"])
    app = inspect_pe(product, setup=False, product="Lexift Next", version=version,
                     description="Lexift Next", filename="lexift-next.exe")
    if not archived or "application_manifest_sha256" in spec:
        require(app["manifest_sha256"] == spec["application_manifest_sha256"].lower()
                and app["manifest_slot"] == [1, 1033] and app["per_monitor_v2"] and app["long_paths"],
                "staged application manifest mismatch")
    require(all(token not in product for token in (b"missing test profile", b"--test-fail-host",
                                                   b"LEXIFT_TEST_CLIPBOARD_NONCE")),
            "unexpected test build")
    deploy = check_helper(spec, payload(blocks, spec["deploy_sha256"]))
    license_data = payload(blocks, spec["license_sha256"])
    require(sha(license_data.replace(b"\r\n", b"\n")) == LICENSE_LF_SHA, "wrong product license")
    notices = payload(blocks, spec["notices_sha256"])
    require(b"Lexift Next" in notices[:160] and b"Third-party notices" in notices[:160]
            and b"NSIS installer engine and zlib compression" in notices, "wrong third-party notices")
    if not archived and spec["payload"] == "current":
        require(f"Windows x64 release of Lexift Next {version}.".encode() in notices[:1024]
                and b"Installer helper / " in notices, "wrong notices version or missing helper")
    return app, deploy


def next_info(path: Path, trusted_sha: str, role: str, trusted_record: str | None = None) -> dict:
    require(re.fullmatch("[a-fA-F0-9]{64}", trusted_sha), "missing trusted Next setup hash")
    require(re.fullmatch(r"Lexift-Next-[a-z0-9.-]+-windows-x86_64-setup\.exe", path.name),
            "expected release NSIS setup, not a proof binary")
    setup = read(path)
    digest = sha(setup)
    require(digest == trusted_sha.lower(), "Next setup differs from trusted build record")
    receipt = read(path.with_suffix(".exe.sha256"), 4096)
    require(receipt.decode("ascii").splitlines() == [f"{digest.upper()}  {path.name}"],
            "unexpected Next SHA256 receipt")
    record = read(path.with_suffix(".exe.json"), 65536)
    if trusted_record is not None:
        require(sha(record) == trusted_record.lower(), "Next build record differs from trusted digest")
    spec = json.loads(record, object_pairs_hook=unique_fields)
    archived = check_manifest(spec, digest, role)
    version = spec["version"]
    require(path.name == f"Lexift-Next-{version}-windows-x86_64-setup.exe", "invalid Next filename")
    stub = inspect_pe(setup, setup=True, product="Lexift Next", version=version,
                      description="Lexift Next Setup")
    header, blocks = unpack(setup, legacy=False)
    require(all(has(header, key) for key in ("com.lexift.next", "InstallId", UNINSTALL + "LexiftNext",
                                             "lexift-next.exe", version)) and not has(header, "com.lexift.app"),
            "unexpected Next NSIS identity")
    app, deploy = check_contents(spec, blocks, archived)
    return {"product": spec["product"], "role": role, "setup": stub, "app": app, "deploy": deploy,
            "setup_sha256": digest, "receipt_sha256": sha(receipt), "record_sha256": sha(record),
            "record_digest_checked": trusted_record is not None, "archived_m7": archived,
            "manifest_digest_checked": "application_manifest_sha256" in spec,
            **{key: spec[key].lower() for key in PAYLOAD_FIELDS}, "deployment_files_match": True}


# This package was originally published as "current". It is never
# interchangeable with the synthetic "previous" upgrade fixture.
TRIAL_RECORD = "859e5d758a0b7214d15b4fd870758c3acac8c0f8a846e62364c7dd50105ea79e"
TRIAL_RECEIPT = "97255b4ecc4567c0321ef99ec4d86d6364192d8d099795e0119c9a19238172f2"


def check_trial_upgrade(previous: dict, current: dict) -> None:
    key = (previous["role"], previous["app"]["version"],
           previous["setup_sha256"].upper(), previous["binary_sha256"].upper())
    require(key[:2] == ("current", "0.1.0-alpha.1") and key in M7
            and previous["deploy_sha256"].upper() == M7[key]
            and previous["archived_m7"] is True and previous["record_digest_checked"] is True
            and previous["record_sha256"] == TRIAL_RECORD and previous["receipt_sha256"] == TRIAL_RECEIPT
            and previous["deployment_files_match"] is True, "unverified M7 trial")
    require(current["role"] == "current" and current["record_digest_checked"] is True and
            current["archived_m7"] is False and current["manifest_digest_checked"] is True and
            current["deployment_files_match"] is True and
            version_key(previous["app"]["version"]) < version_key(current["app"]["version"]) and
            all(previous[k].lower() != current[k].lower() for k in
                ("binary_sha256", "setup_sha256", "record_sha256")), "expected later Next build")


class Options(argparse.ArgumentParser):
    def error(self, message: str) -> None:
        # argparse would normally echo unrecognized arguments, including paths.
        raise ValueError("invalid package options")


def main() -> None:
    parser = Options(description=__doc__, allow_abbrev=False)
    parser.add_argument("--old", type=Path, required=True)
    parser.add_argument("--next", type=Path, required=True)
    parser.add_argument("--next-sha256", required=True)
    parser.add_argument("--next-record-sha256")
    parser.add_argument("--previous", type=Path)
    parser.add_argument("--from-m7", action="store_true")
    parser.add_argument("--previous-sha256")
    parser.add_argument("--previous-record-sha256")
    args = parser.parse_args()
    require(bool(args.previous) == bool(args.previous_sha256), "incomplete upgrade pair")
    require(not args.from_m7 or (args.previous and args.previous_record_sha256 and args.next_record_sha256),
            "missing trusted trial input")
    require(args.previous is not None or args.previous_record_sha256 is None, "unexpected previous record")
    if args.previous:
        require((args.previous_record_sha256 is None) == (args.next_record_sha256 is None),
                "incomplete trusted build record pair")
    old = legacy_info(args.old)
    current = next_info(args.next, args.next_sha256, "current", args.next_record_sha256)
    previous = None
    if args.previous:
        role = "current" if args.from_m7 else "previous"
        previous = next_info(args.previous, args.previous_sha256, role, args.previous_record_sha256)
        if args.from_m7:
            check_trial_upgrade(previous, current)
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
