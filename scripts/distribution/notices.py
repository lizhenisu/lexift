"""License collection from locked release packages, including documented exceptions."""
from __future__ import annotations

from collections import defaultdict
from html.parser import HTMLParser
from pathlib import Path
import re

from graph import OVERRIDES, ROOT, command, require, sha

EXTRA = Path(__file__).resolve().parent / "licenses"
AK_MIT = ROOT / "third_party/accesskit_windows/LICENSE-MIT"
CHROMIUM = EXTRA / "accesskit-chromium.txt"
TAFFY = EXTRA / "taffy.txt"
MIT_HASH = "23f18e03dc49df91622fe2a76176497404e46ced8a715d9d2b67a7446571cca3"
CR_HASH = "845022e0c1db1abb41a6ba4cd3c4b674ec290f3359d9d3c78ae558d4c0ed9308"
TAFFY_HASH = "f97daf1a0124413dccf399a4e6626b4b74acd05282f80b6d64ac82225650b77a"
SEA_FIX = "https://gitlab.redox-os.org/redox-os/seahash/-/raw/3088c5c912b70b586d27bf553fbe964e025a2c89/LICENSE"
AK = {
    "accesskit-0.25.2": "f3026222559c7f5f46d8f25cb7404de68eb149f0",
    "accesskit_consumer-0.39.3": "6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8",
    "accesskit_windows-0.35.3": "6d0a5fef47a2b4a4395b8689eb6db9d35874f7f8",
}
# These archives explicitly offer Apache-2.0, but omit the actual license file.
# Include the official text and their own source-level copyright notices.
APACHE = {
    "lyon_geom-1.0.20", "lyon_path-1.0.19", "mac-0.1.1", "profiling-1.0.18",
    "svg_fmt-0.4.5", "zune-inflate-0.2.54",
}
LEGAL = re.compile(r"^(?:licen[cs]e|copying|copyright|notice|unlicense|authors|patents|third[-_]party|acknowledg)", re.I)
COMMENT = re.compile(r"(?m)(?:^[ \t]*//[^\n]*(?:\n|$))+|/\*[\s\S]{0,12000}?\*/")
COPY = re.compile(r"copyright\s+(?:\(c\)|©|\d{4}|mozilla|the [A-Z])|permission is hereby granted|"
                  r"redistribution and use in source and binary|permission to use, copy, modify", re.I)
CHOICES = {
    "MIT": ("permission is hereby granted", "copies or substantial portions"),
    "Apache-2.0": ("apache license", "terms and conditions for use", "limitation of liability"),
    "BSD-3-Clause": ("redistribution and use in source and binary", "negligence", "endorse"),
    "BSD-2-Clause": ("redistribution and use in source and binary", "negligence"),
    "Unicode-3.0": ("unicode license v3", "copyright and permission notice"),
    "0BSD": ("permission to use, copy, modify", "for any purpose"),
    "Zlib": ("provided", "as-is", "altered source versions"),
    "CC0-1.0": ("creative commons", "waiver", "affirmer"),
    "BSL-1.0": ("boost software license", "copyright notices", "permission is hereby granted"),
    "Unlicense": ("this is free and unencumbered software", "public domain"),
}


def read(path: Path, expected=None):
    text = path.read_text("utf-8-sig")
    require(not expected or sha(text.encode()) == expected, "License evidence digest changed")
    return text.strip()


class RustText(HTMLParser):
    """Retain text, including preformatted license bodies, from rustup's library notices."""
    def __init__(self):
        super().__init__()
        self.parts = []
        self.pre = False

    def handle_starttag(self, tag, attrs):
        if tag in ("br", "h1", "h2", "h3", "p", "summary", "li", "div", "pre"):
            self.parts.append("\n")
        if tag == "pre":
            self.pre = True

    def handle_endtag(self, tag):
        if tag == "pre":
            self.pre = False
        if tag in ("h1", "h2", "h3", "p", "summary", "li", "div", "pre"):
            self.parts.append("\n")

    def handle_data(self, text):
        self.parts.append(text if self.pre else re.sub(r"\s+", " ", text))

    def render(self):
        value = "\n".join(line.rstrip() for line in "".join(self.parts).splitlines())
        return re.sub(r"\n{3,}", "\n\n", value).strip()


def compiled_headers(unit):
    """Collect unique legal comments only from rustc's target dep-info inputs."""
    notices = set()
    for path in sorted(set(unit.files)):
        if path.suffix != ".rs" or not path.is_relative_to(unit.root):
            continue
        data = path.read_bytes()
        if b"copyright" not in data.lower() and b"Permission is hereby granted" not in data:
            continue
        for match in COMMENT.finditer(data.decode("utf-8")):
            block = match.group().strip()
            if not COPY.search(block):
                continue
            if block.startswith("/*"):
                block = block[2:-2]
            block = re.sub(r"(?m)^[ \t]*(?:(?:\* ?)?//[!/]? ?|\* ?)", "", block).strip()
            notices.add(block)
    return "\n\n".join(sorted(notices))


def normalize(expression):
    return re.sub(r"\s*/\s*", " OR ", expression).strip()


def verify_spdx(package, expression, docs):
    choices = expression.split(" OR ")
    require(all(c in CHOICES or c in ("Apache-2.0 WITH LLVM-exception", "MIT-0") for c in choices),
            f"Review new SPDX expression for {package}")
    text = " ".join("\n".join(docs).casefold().split())
    for kind in choices:
        if kind in CHOICES and all(fragment in text for fragment in CHOICES[kind]):
            return kind
    require(False, f"No matching license text for {package}")


class Notices:
    def __init__(self, graph, binary: bytes):
        self.graph = graph
        self.texts = {}
        self.references = defaultdict(set)
        self.deps = []
        self.helper = []
        self.exceptions = {}
        self.rust = command("rustc", "-vV")
        self.rust_version = re.search(r"release: (\S+)", self.rust).group(1)
        self.rust_commit = re.search(r"commit-hash: (\S+)", self.rust).group(1)
        require(self.rust_commit.encode() in binary, "Rust toolchain does not match this release")
        self.rust_doc = Path(command("rustc", "--print", "sysroot")) / "share/doc/rust"
        self.apache = read(self.rust_doc / "licenses/Apache-2.0.txt")

    def add(self, source, text):
        require(text and "\0" not in text, "Empty or unreadable license body")
        key = sha(text.encode())
        label = "N" + key[:10].upper()
        self.references[label].add(source)
        previous = self.texts.setdefault(label, text)
        require(previous == text, "Unexpected notice identifier collision")
        return label

    def source_docs(self, unit):
        package = unit.key
        docs = {}
        for f in sorted(unit.root.iterdir(), key=lambda p: p.name.casefold()):
            if f.is_file() and LEGAL.match(f.name):
                docs[f.name] = read(f)
        if declared := unit.meta.get("license_file"):
            location = unit.root / declared
            require(location.resolve().is_relative_to(unit.root), f"External license path for {package}")
            docs[location.relative_to(unit.root).as_posix()] = read(location)

        # Include third-party tables and vendored modules, excluding example
        # and test-only data and the unselected SQLCipher implementation.
        if unit.meta["name"] == "regex-syntax":
            docs["src/unicode_tables/LICENSE-UNICODE"] = read(unit.root/"src/unicode_tables/LICENSE-UNICODE")
        if unit.meta["name"] == "tracing-core" and any(f.parent.name == "spin" for f in unit.files):
            docs["src/spin/LICENSE"] = read(unit.root/"src/spin/LICENSE")

        if package in AK:
            revision = AK[package]
            require(unit.source_sha == revision or (
                unit.root == ROOT/"third_party/accesskit_windows" and revision in read(unit.root/"PATCH.md")),
                "Unexpected AccessKit revision")
            docs["LICENSE-MIT"] = read(AK_MIT, MIT_HASH)
            docs["LICENSE.chromium"] = read(CHROMIUM, CR_HASH)
            self.exceptions[package] = {
                "source": f"https://github.com/AccessKit/accesskit/tree/{revision}",
                "files": ["LICENSE-MIT", "LICENSE.chromium"],
                "reason": "AccessKit includes Chromium-derived code declared in source headers.",
            }
            if unit.root == ROOT/"third_party/accesskit_windows":
                self.exceptions[package]["patch"] = "Lexift Next changes provider retirement and UI Automation teardown."
        elif package in ("gpui-kit-0.13.0", "gpui-kit-assets-0.13.0", "rust-i18n-support-4.2.4"):
            name, file = ("rust-i18n","LICENSE") if package.startswith("rust-i18n") else ("gpui-base","LICENSE-APACHE")
            donor = self.graph.named(name)
            require(unit.source_sha and unit.source_sha == donor.source_sha, "Same-revision license needed")
            docs[file] = read(donor.root/file)
            self.exceptions[package] = {"source": f"{donor.key}/{file}", "reason": "Same repository and commit.",
                                        "revision": unit.source_sha}
        elif package in APACHE:
            require("Apache-2.0" in normalize(unit.meta["license"]).split(" OR "), "Missing Apache option")
            docs["Apache-2.0.txt"] = self.apache
            self.exceptions[package] = {"source": "https://www.apache.org/licenses/LICENSE-2.0",
                                        "reason": "Cargo manifest offers Apache-2.0. Text supplied by the Rust toolchain."}
        elif package == "seahash-4.1.0":
            require(unit.source_sha == "94b632aeac099031c373599313d5b5f0acbbaec0", "SeaHash revision changed")
            docs["LICENSE"] = read(AK_MIT, MIT_HASH)
            self.exceptions[package] = {"source": SEA_FIX, "sha256": MIT_HASH,
                "reason": "Upstream added the missing MIT text after 4.1.0. The text matches the local MIT file byte-for-byte."}
        elif package == "taffy-0.16.1":
            require(unit.source_sha == "d0ab9cf7344d702d2d24774d31e5237bde989c14", "Taffy revision changed")
            docs["LICENSE"] = read(TAFFY, TAFFY_HASH)
            self.exceptions[package] = {
                "source": f"https://github.com/DioxusLabs/taffy/blob/{unit.source_sha}/LICENSE",
                "reason": "License from the published package's exact commit.", "sha256": TAFFY_HASH,
            }
        require(docs, f"No license material found for {package}")
        return docs

    def packages(self):
        for key, unit in self.graph.external.items():
            docs = self.source_docs(unit)
            if not unit.checksum:
                require(key in OVERRIDES and unit.root == ROOT / "third_party" / unit.meta["name"],
                        f"Missing patch record for {key}")
                self.exceptions.setdefault(key, {}).update(OVERRIDES[key])
                self.exceptions[key]["upstream"] = f"https://crates.io/crates/{unit.meta['name']}/{unit.meta['version']}"
            expression = normalize(unit.meta["license"])
            choice = verify_spdx(key, expression, docs.values())
            if extra := compiled_headers(unit):
                docs["copyright and permission notices in source"] = extra
            references = {origin: self.add(f"{key} / {origin}", text) for origin, text in docs.items()}
            self.deps.append({
                "name": unit.meta["name"], "version": unit.meta["version"],
                "declared": unit.meta["license"], "spdx": expression, "covered_option": choice,
                "source": f"https://crates.io/crates/{unit.meta['name']}/{unit.meta['version']}"
                          if unit.checksum else unit.root.relative_to(ROOT).as_posix(),
                "crate_sha256": unit.checksum, "git_revision": unit.source_sha or AK.get(key),
                "features": unit.features, "fingerprint": f"{unit.fingerprint:016x}",
                "runtime_dependencies": self.graph.edges[key], "documents": references,
                "review": self.exceptions.get(key),
            })

    def toolchain(self):
        markup = read(self.rust_doc / "COPYRIGHT-library.html")
        parser = RustText()
        parser.feed(markup)
        text = parser.render()
        require("The Rust Standard Library" in text and "Out-of-tree dependencies" in text,
                "Unrecognized Rust library notice format")
        ids = [self.add("Rust standard library / COPYRIGHT-library.html", text)]
        for name in ["MIT", "Apache-2.0", "LLVM-exception", "BSD-2-Clause", "Unicode-3.0"]:
            path = self.rust_doc/"licenses"/f"{name}.txt"
            ids.append(self.add("Rust standard library / " + path.name, read(path)))
        return ids

    def include_helper(self, helper):
        require(self.rust_commit == helper.rust_commit, "Mismatched Rust toolchains")
        self.helper = helper.deps
        for label, text in helper.texts.items():
            for source in helper.references[label]:
                require(self.add(source, text) == label, "Installer notice mismatch")

    def render(self, supplement):
        standard = self.toolchain()
        lines = [
            "Lexift Next   |   Third-party notices   /   第三方许可声明",
            "=" * 78, "",
            "This file accompanies the Windows x64 release of Lexift Next " + self.graph.app.meta["version"] + ".",
            "The package index lists the target runtime dependency graph. Rust build tools,",
            "procedural macros and test-only packages are excluded. Link-time removal of",
            "unused code may leave only part of a package in the final executable.",
            "License expressions are reproduced using SPDX notation. The identifiers in",
            "brackets refer to the complete notices below. Identical texts appear once.",
            "A listed alternative is sufficient when a package offers a choice. Separate",
            "terms on bundled assets and portions of a package continue to apply.",
            "", "下表按运行时依赖列出组件、版本和许可证。方括号中的编号对应文末原文。",
            "同一份许可正文只收录一次。字体由系统提供。具体资源的附加条款见下文。", "",
            "Bundled assets, native code and local modifications / 资源与本地修改", "-" * 78,
            *supplement, "",
            "Rust standard library " + self.rust_version + "   [ " + ", ".join(standard) + " ]",
            "The toolchain's complete library notices cover multiple target platforms.",
            "", "Runtime Rust packages / 运行时 Rust 依赖", "-" * 78,
        ]
        for p in self.deps:
            labels = ", ".join(dict.fromkeys(p["documents"].values()))
            lines.append(f"{p['name']} {p['version']}   |   {p['spdx']}")
            lines.append(f"    [ {labels} ]")
        if self.helper:
            lines.extend(["", "Installer helper / 安装程序临时助手", "-" * 78,
                          "The installer extracts lexift-deploy temporarily. Its packages are",
                          "listed separately. The helper is not installed with Lexift Next.", ""])
            for p in self.helper:
                labels = ", ".join(dict.fromkeys(p["documents"].values()))
                lines.append(f"{p['name']} {p['version']}   |   {p['spdx']}")
                lines.append(f"    [ {labels} ]")
        lines.extend(["", "License texts and attributions / 许可与署名原文", "=" * 78])
        for label, text in sorted(self.texts.items()):
            lines.extend(["", "[" + label + "]", *sorted(self.references[label]), "-" * 78, text, ""])
        return "\n".join(lines)
