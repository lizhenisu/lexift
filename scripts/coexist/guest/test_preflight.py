"""Small synthetic controls. No files, executables or drive mappings under test are opened."""
import json
from pathlib import Path, PureWindowsPath
import struct
import sys
import unittest
from unittest.mock import patch
import zlib

sys.path.insert(0, str(Path(__file__).resolve().parent))
import preflight as check
from pe_resource import read_manifest


VERSION = "0.1.0-alpha.2"
NAME = f"Lexift-Next-{VERSION}-windows-x86_64-setup.exe"
XML = b"""<assembly xmlns:v="urn:schemas-microsoft-com:asm.v3"
    xmlns:s="http://schemas.microsoft.com/SMI/2016/WindowsSettings">
    <v:requestedExecutionLevel level="asInvoker" uiAccess="false"/>
    <v:application><v:windowsSettings>
        <s:dpiAwareness>PerMonitorV2</s:dpiAwareness>
        <s:longPathAware>true</s:longPathAware>
    </v:windowsSettings></v:application>
</assembly>"""
APP = b"application marker"
DEPLOY = b"temporary helper marker"
LICENSE = b"controlled license\n"
NOTICES = (f"Lexift Next   |   Third-party notices\nWindows x64 release of Lexift Next {VERSION}.\n"
           "Installer helper / fixture\nNSIS installer engine and zlib compression").encode()


def stream(parts):
    # A non-executable prefix and a real NSIS-style solid record stream.
    keys = ("com.lexift.next", "InstallId", check.UNINSTALL + "LexiftNext", "lexift-next.exe", VERSION, "")
    header = "\0".join(keys).encode("utf-16-le")
    body = b"".join(struct.pack("<I", len(part)) + part for part in (header, *parts))
    encoder = zlib.compressobj(wbits=-15)
    body = encoder.compress(body) + encoder.flush()
    segment = bytes(4) + b"\xef\xbe\xad\xdeNullsoftInst" + struct.pack("<II", len(header), len(body) + 32) + body
    return bytes(512) + segment + struct.pack("<I", zlib.crc32(segment))


def metadata(data, **fields):
    if fields["setup"]:
        return {"version": VERSION}
    filename = fields["filename"]
    expected = {"lexift-next.exe": APP, "lexift-deploy.exe": DEPLOY}
    if data != expected[filename]:
        raise ValueError("wrong synthetic PE role")
    return dict(version=VERSION, filename=filename, manifest_slot=[1, 1033], **read_manifest(XML))


class PackageControls(unittest.TestCase):
    def setUp(self):
        self.parts = [APP, DEPLOY, LICENSE, NOTICES]
        self.spec = dict(
            version=VERSION, payload="current", product="com.lexift.next", target="x86_64-pc-windows-msvc",
            install_mode="current-user", signing="NotSigned", nsis_sha256="1" * 64, mt_sha256="2" * 64,
            cargo_binary_sha256="3" * 64, application_manifest_sha256=check.sha(XML).upper(),
            **dict(zip(check.PAYLOAD_FIELDS, (check.sha(data).upper() for data in self.parts), strict=True))
        )

    def verify(self, *, record_hash=None, duplicate=False):
        data = stream(self.parts)
        digest = check.sha(data)
        record = json.dumps(dict(self.spec, setup_sha256=digest.upper())).encode()
        if duplicate:
            record = b'{"version":"not-used",' + record[1:]
        receipt = f"{digest.upper()}  {NAME}\r\n".encode("ascii")
        with patch.object(check, "read", side_effect=[data, receipt, record]), \
             patch.object(check, "inspect_pe", side_effect=metadata), \
             patch.object(check, "LICENSE_LF_SHA", check.sha(LICENSE)):
            result = check.next_info(Path(NAME), digest, "current", record_hash)
        self.assertEqual(result["record_sha256"], check.sha(record))
        self.assertEqual(result["receipt_sha256"], check.sha(receipt))
        return result

    def test_original_trial_is_only_valid_as_an_explicit_separate_upgrade(self):
        key, = [k for k in check.M7 if k[0] == "current"]
        trial = dict(role=key[0], app=dict(version=key[1]), setup_sha256=key[2].lower(),
                     binary_sha256=key[3].lower(), deploy_sha256=check.M7[key].lower(),
                     archived_m7=True, deployment_files_match=True, record_digest_checked=True,
                     record_sha256=check.TRIAL_RECORD, receipt_sha256=check.TRIAL_RECEIPT)
        current = dict(role="current", app=dict(version="0.1.0-rc.1"), setup_sha256="1"*64,
                       binary_sha256="2"*64, archived_m7=False, manifest_digest_checked=True,
                       deployment_files_match=True, record_digest_checked=True, record_sha256="3"*64)
        check.check_trial_upgrade(trial, current)
        for field, value in [("role", "previous"), ("app", dict(version="0.1.0-alpha.0")),
                             ("setup_sha256", "0"*64), ("binary_sha256", "1"*64),
                             ("deploy_sha256", "9"*64), ("archived_m7", False),
                             ("receipt_sha256", "3"*64), ("record_sha256", "5"*64),
                             ("deployment_files_match", False), ("record_digest_checked", 1)]:
            with self.subTest(source=field):
                self.assertRaises(ValueError, check.check_trial_upgrade, {**trial, field: value}, current)
        for field, value in [("role", "previous"), ("app", trial["app"]), ("archived_m7", True),
                             ("app", dict(version="0.1.0-alpha.0")), ("manifest_digest_checked", False),
                             ("record_digest_checked", False), ("binary_sha256", key[3])]:
            with self.subTest(destination=field):
                self.assertRaises(ValueError, check.check_trial_upgrade, trial, {**current, field: value})

    def test_trusted_setup_and_separate_record_receipt(self):
        result = self.verify()
        self.assertFalse(result["record_digest_checked"])
        self.assertTrue(result["manifest_digest_checked"])
        self.assertEqual(result["deploy"]["filename"], "lexift-deploy.exe")
        pinned = self.verify(record_hash=result["record_sha256"])
        self.assertTrue(pinned["record_digest_checked"])
        self.spec["mt_sha256"] = "4" * 64
        with self.assertRaisesRegex(ValueError, "trusted digest"):
            self.verify(record_hash=result["record_sha256"])

    def test_one_block_must_never_certify_four_different_roles(self):
        self.parts = [APP]
        for field in check.PAYLOAD_FIELDS:
            self.spec[field] = check.sha(APP).upper()
        with self.assertRaisesRegex(ValueError, "roles share"):
            self.verify()

    def test_swapped_components_do_not_match_their_roles(self):
        for a, b in [("deploy_sha256", "binary_sha256"), ("notices_sha256", "license_sha256")]:
            with self.subTest(role=a):
                self.spec[a], self.spec[b] = self.spec[b], self.spec[a]
                with self.assertRaisesRegex(ValueError, "wrong"):
                    self.verify()
                self.spec[a], self.spec[b] = self.spec[b], self.spec[a]

    def test_distinct_rows_still_need_complete_unique_contents(self):
        self.parts.append(DEPLOY)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.verify()
        self.parts = self.parts[:3]
        with self.assertRaisesRegex(ValueError, "missing"):
            self.verify()

    def test_composed_manifest_is_mandatory_and_bound_to_pe_bytes(self):
        self.spec["application_manifest_sha256"] = "0" * 64
        with self.assertRaisesRegex(ValueError, "manifest mismatch"):
            self.verify()
        del self.spec["application_manifest_sha256"]
        with self.assertRaisesRegex(ValueError, "missing package digest"):
            self.verify()

    def test_duplicate_fields_and_unverified_signature_claims_stop(self):
        with self.assertRaisesRegex(ValueError, "duplicate manifest"):
            self.verify(duplicate=True)
        self.spec["signing"] = "Valid"
        with self.assertRaisesRegex(ValueError, "signing claim"):
            self.verify()

    def test_only_pinned_m7_pairs_can_lack_composition_fields(self):
        for field in check.COMPOSITION:
            del self.spec[field]
        for role, version, setup, binary in check.M7:
            with self.subTest(version=version):
                self.spec.update(version=version, payload=role, setup_sha256=setup, binary_sha256=binary)
                self.spec["deploy_sha256"] = check.M7[role, version, setup, binary]
                self.assertTrue(check.check_manifest(self.spec, setup.lower(), role))
                self.spec["deploy_sha256"] = "A" * 64
                with self.assertRaisesRegex(ValueError, "M7 helper digest"):
                    check.check_manifest(self.spec, setup.lower(), role)
                self.spec["setup_sha256"] = "5" * 64
                with self.assertRaisesRegex(ValueError, "missing package digest"):
                    check.check_manifest(self.spec, "5" * 64, role)

    def test_absent_resources_never_qualify_a_rebuilt_helper(self):
        image = bytearray(512)
        image[:2] = b"MZ"
        struct.pack_into("<I", image, 60, 80)
        struct.pack_into("<4sHH", image, 80, b"PE\0\0", 0x8664, 1)
        struct.pack_into("<HHH", image, 100, 240, 2, 0x20B)
        struct.pack_into("<H", image, 104+68, 2)
        struct.pack_into("<I", image, 104+108, 16)
        self.spec["setup_sha256"] = check.sha(stream(self.parts)).upper()
        key = tuple(self.spec[k] for k in ("payload", "version", "setup_sha256", "binary_sha256"))
        self.spec["deploy_sha256"] = check.sha(image).upper()
        with self.assertRaisesRegex(ValueError, "resource size"):
            check.check_helper(self.spec, image)
        with patch.dict(check.M7, {key: self.spec["deploy_sha256"]}):
            summary = check.check_helper(self.spec, image)
            self.assertIsNone(summary["version"])
            self.assertEqual(summary["execution_level"], "manifest absent")
            with self.assertRaisesRegex(ValueError, "M7 helper digest"):
                check.check_helper(self.spec, image + b"1")
            with patch.object(check, "pe_layout", return_value=([], 0, 1)):
                with self.assertRaisesRegex(ValueError, "archived helper resources"):
                    check.check_helper(self.spec, image)

    def test_notice_version_mismatch_is_rejected_even_if_its_hash_matches(self):
        self.parts[-1] = NOTICES.replace(VERSION.encode(), b"0.0.1")
        self.spec["notices_sha256"] = check.sha(self.parts[-1]).upper()
        with self.assertRaisesRegex(ValueError, "notices version"):
            self.verify()

    def test_nsis_crc_rejects_changed_record_bytes(self):
        data = bytearray(stream(self.parts))
        data[-5] ^= 1
        with self.assertRaisesRegex(ValueError, "CRC"):
            check.unpack(bytes(data), legacy=False)

    def test_manifest_ui_access_and_exact_resource_bytes(self):
        accepted = read_manifest(XML)
        self.assertTrue(accepted["long_paths"] and accepted["per_monitor_v2"])
        self.assertNotEqual(accepted["manifest_sha256"], read_manifest(XML + b"\0")["manifest_sha256"])
        self.assertFalse(read_manifest(XML.replace(b"PerMonitorV2", b"System"))["per_monitor_v2"])
        with self.assertRaisesRegex(ValueError, "elevation"):
            read_manifest(XML.replace(b'uiAccess="false"', b'uiAccess="true"'))

    def test_lexical_rejections_precede_all_device_or_file_queries(self):
        with patch.object(check, "drive_target", side_effect=AssertionError("unexpected query")):
            for invalid in (r"\\server\packages\file", r"C:\dir\..\file", r"C:\file:stream",
                            r"C:\dir.\file", "C:\\dir \\file", r"C:\NUL.txt", r"\\?\C:\file"):
                with self.subTest(path=invalid), self.assertRaises(ValueError):
                    check.validate_path(PureWindowsPath(invalid))

    def test_only_local_disk_and_optical_paths_are_eligible(self):
        sample = PureWindowsPath(r"R:\packages\setup.exe")
        for local in (r"\Device\CdRom2", r"\Device\HarddiskVolume4"):
            with patch.object(check, "drive_target", return_value=local):
                check.validate_path(sample)
        for other in (r"\Device\Mup\share", r"\??\D:\mapped", r"\Device\Remote\volume8"):
            with patch.object(check, "drive_target", return_value=other), self.assertRaises(ValueError):
                check.validate_path(sample)

    def test_version_order_and_noncanonical_numbers(self):
        self.assertLess(check.version_key("0.1.0-rc.1"), check.version_key("0.1.0"))
        for invalid in ("01.2.3", "0.1.0-rc.01", "1.2.65536", "0.0.1-rc.９"):
            with self.assertRaises(ValueError):
                check.version_key(invalid)


if __name__ == "__main__":
    unittest.main()
