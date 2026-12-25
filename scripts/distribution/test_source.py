"""Exercise package identity in a private target directory. Never run a package."""
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parent))
import source


class SourceTests(unittest.TestCase):
    def setUp(self):
        # The tested implementation must still recognize these as plain local files.
        root = source.ROOT / "target/m7/source-tests" / uuid.uuid4().hex
        root.mkdir(parents=True)
        self.scope = source.regular(root, folder=True)
        patcher = patch.object(source, "ROOT", self.scope)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.stamp = "20261225T000000.0000000Z"
        self.base = self.scope/"target/m7/packaging"/self.stamp
        self.current = self.base/"current"
        self.current.mkdir(parents=True)
        self.info = dict(schema=1, version="0.1.0-alpha.1", commit="1"*40, tree="2"*40,
                         inputs_clean=True, input_count=3, inputs_sha256="A"*64)
        self.name = source.SETUP.format(self.info["version"])
        self.file = self.current/self.name
        self.file.write_bytes(b"synthetic, not an executable")
        self.meta = self.current/(self.name+".json")
        self.check = self.current/(self.name+".sha256")
        self.spec = dict(product="com.lexift.next", payload="current", version=self.info["version"],
                         target="x86_64-pc-windows-msvc", install_mode="current-user",
                         setup_sha256=source.digest(self.file))
        source.write(self.meta, self.spec)
        self.check.write_text(self.spec["setup_sha256"]+"  "+self.name+"\n", encoding="ascii")

    def test_input_order_path_and_bytes(self):
        (self.scope/"crates").mkdir()
        (self.scope/"LICENSE").write_bytes(b"license")
        a = self.scope/"crates/a.rs"
        a.write_bytes(b"line\r\n")
        names = [b"LICENSE", b"crates/a.rs"]
        first = source.fingerprint(names)
        self.assertEqual(first, source.fingerprint(names[::-1]))
        a.write_bytes(b"line\n")
        self.assertNotEqual(first, source.fingerprint(names))
        (self.scope/"crates/b.rs").write_bytes(b"line\r\n")
        self.assertNotEqual(first, source.fingerprint([b"LICENSE", b"crates/b.rs"]))
        for bad in (b"../x", b"crates/../x", b"unrelated", b"C:/x", b"crates/.env",
                    b"crates/x.key", b"crates/a.rs", b"crates/a.rs:suffix"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                source.fingerprint(names + [bad])

    def test_reject_changed_version_or_setup(self):
        for key, value in (("version", "0.2.0"), ("payload", "previous"), ("setup_sha256", "1"*64),
                           ("product", "other"), ("target", "other"), ("install_mode", "other")):
            self.meta.write_text(json.dumps(dict(self.spec, **{key: value})), encoding="ascii")
            with self.subTest(key=key), self.assertRaises(ValueError):
                source.bundle(self.info, self.current, self.name)
        self.meta.write_text(json.dumps(self.spec), encoding="ascii")
        self.check.write_text(self.spec["setup_sha256"]+"  other.exe\n", encoding="ascii")
        with self.assertRaises(ValueError):
            source.bundle(self.info, self.current, self.name)

    def test_reject_renamed_proof_or_mismatched_sidecar(self):
        with patch.object(source, "snapshot", return_value=self.info), redirect_stdout(StringIO()):
            source.execute("begin", self.stamp)
            with self.assertRaises(FileExistsError):
                source.execute("begin", self.stamp)
            source.execute("seal", self.stamp)
            source.execute("check", self.stamp)
            with self.assertRaises(FileExistsError):
                source.execute("seal", self.stamp)
            self.meta.write_text(json.dumps(self.spec), encoding="ascii")
            with self.assertRaises(ValueError):
                source.execute("check", self.stamp)
        with self.assertRaises(ValueError):
            source.bundle(self.info, self.current, self.name.replace(".exe", "-proof-zh.exe"))

    def test_drift_prevents_new_record(self):
        with patch.object(source, "snapshot", return_value=self.info):
            source.execute("begin", self.stamp)
        for change in ({"inputs_clean": False}, {"inputs_sha256": "B"*64}, {"commit": "3"*40}):
            with patch.object(source, "snapshot", return_value={**self.info, **change}), self.assertRaises(ValueError):
                source.execute("seal", self.stamp)
        self.assertFalse((self.current/(self.name+".source.json")).exists())
        for invalid in ("..", "../"+self.stamp, self.stamp+"/file"):
            with self.assertRaises(ValueError):
                source.execute("check", invalid)


if __name__ == "__main__":
    unittest.main()
