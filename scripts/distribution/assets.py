"""Inspect embedded data separately from the set of Cargo dependencies."""
from __future__ import annotations

import re
from graph import ROOT, require, load, sha
from notices import read


def reviewed_inputs(graph, *, helper=False):
    """Inventory packaged data, including inputs eliminated at link time.

    Graph already compares each listed file against its locked registry archive.
    The deployment helper has no UI, shaders, icons or time zone database.
    """
    allowed = {".rs", ".md", ".natvis"}
    if not helper:
        allowed.update({".svg", ".json", ".cso", ".dat", ".py"})
    result = {}
    for key, unit in graph.external.items():
        for path in set(unit.files):
            if path.suffix.lower() in allowed:
                continue
            require(path.is_relative_to(unit.root), f"Unexpected generated data in {key}")
            file = path.relative_to(unit.root).as_posix()
            name = unit.meta["name"]
            if name == "ort":
                known = file == "src/value/impl_tensor/identity.ort"
            elif name == "rustls-pki-types":
                known = re.fullmatch(r"src/data/alg-[a-z0-9-]+\.der", file)
            elif name in {"icu_normalizer_data", "icu_properties_data"} or (
                    not helper and re.fullmatch("icu_[a-z_]+_data", name)):
                known = re.fullmatch(r"data/[a-z0-9_]+\.rs\.data", file)
            else:
                known = False
            require(known and path.stat().st_size > 0, f"New resource type in {key}")
            result.setdefault(key, {})[file] = sha(path.read_bytes())
    return {key: dict(sorted(items.items())) for key, items in sorted(result.items())}


def backend_changes(book):
    for key, unit in book.graph.external.items():
        if not unit.checksum and unit.meta["name"].startswith("gpui-pre-"):
            change = book.exceptions.get(key, {}).get("change")
            require(isinstance(change, str) and change.strip(), f"Missing platform note for {key}")
            yield f"{key}   |   {change}"


def inspect_assets(book, data: bytes):
    graph = book.graph
    kit = graph.named("gpui-kit-assets")
    provenance = load(kit.root/"lucide.json")
    lucide = read(ROOT/"assets/licenses/Lucide.txt")
    require(lucide == read(kit.root/"LICENSE-LUCIDE") and "Cole Bemis" in lucide
            and "ISC License" in lucide and "MIT License" in lucide, "Unexpected Lucide/Feather license")
    label = book.add("Lucide and Feather / assets/licenses/Lucide.txt", lucide)

    # Compare the SVG documents in the linked image, not the full catalog that
    # RustEmbed makes rustc list in its dep-info.
    icons = {}
    for path in sorted((kit.root/"assets/icons").glob("*.svg")):
        body = path.read_bytes()
        doc = body[body.index(b"<svg"):body.rindex(b"</svg>")+6]
        icons.setdefault(doc, []).append(path.name)
    base = graph.named("gpui-base")
    inline = {f.relative_to(base.root).as_posix(): f.read_bytes() for f in base.files
              if f.suffix == ".rs" and f.is_relative_to(base.root)}
    found = {}
    for start in re.finditer(br"<svg\b", data):
        end = data.find(b"</svg>", start.start(), start.start()+65536)
        if end == -1:
            continue
        doc = data[start.start():end+6]
        if doc in icons:
            sources = [kit.key + "/assets/icons/" + name for name in icons[doc]]
        else:
            sources = [base.key + "/" + name for name, src in inline.items() if doc in src]
        require(sources, "Unreviewed SVG body in executable")
        found[sha(doc)] = sources
    require(found, "No embedded GPUI assets detected")

    sqlite = graph.named("libsqlite3-sys")
    require("bundled" in sqlite.features and not any("sqlcipher" in f for f in sqlite.features),
            "Review SQLite build features")
    source = (sqlite.root/"sqlite3/sqlite3.c").read_bytes()
    def definition(name):
        return re.search(br'#define ' + name + br'\s+"([^"]+)"', source)[1].decode("ascii")
    version, identifier = definition(b"SQLITE_VERSION"), definition(b"SQLITE_SOURCE_ID")
    require(version.encode() in data and identifier.encode() in data, "SQLite source and binary differ")
    statement = source.split(b"** 2001 September 15", 1)[1].split(b"**********", 1)[0]
    statement = re.sub(r"(?m)^\*\* ?", "", statement.decode()).strip()
    sqlite_label = book.add(f"SQLite {version} / sqlite3.c", statement)

    shaders = sorted(set(p for p in graph.named("gpui-pre-d3d11").files if p.suffix == ".cso"))
    require(shaders and all(f.read_bytes().startswith(b"DXBC") for f in shaders),
            "Missing compiled Direct3D shaders")
    linked = [f.name for f in shaders if f.read_bytes() in data]
    require(linked, "Expected embedded Direct3D shaders")
    tz = []
    for key, unit in graph.external.items():
        if unit.meta["name"] == "jiff-tzdb":
            for path in set(u for u in unit.files if u.suffix == ".dat"):
                block = path.read_bytes()
                tz.append({"package": key, "source": "https://data.iana.org/time-zones/tzdb/LICENSE",
                           "sha256": sha(block), "intact_blob_in_image": block in data})
    require(tz, "Review time zone data source")

    # Check font files both in compiler inputs and in their original archives.
    # Any future font becomes a review gate, including compressed web fonts.
    fonts = []
    ext = {".ttf", ".otf", ".ttc", ".woff", ".woff2"}
    known = {
        "gpui-pre": "test_fonts/",
        "ttf-parser": ("examples/wasm/", "tests/fonts/"),
        "fontdb": "tests/fonts/",
    }
    for key, unit in graph.units.items():
        require(not any(p.suffix.lower() in ext for p in unit.files), f"Review bundled font in {key}")
        if unit.workspace:
            continue
        for path in unit.root.rglob("*"):
            if path.suffix.lower() not in ext or not path.is_file():
                continue
            relative = path.relative_to(unit.root).as_posix()
            require(relative.startswith(known.get(unit.meta["name"], ())), f"New font in {key}")
            require(path.read_bytes() not in data, f"Unexpected font payload in {key}")
            fonts.append({"file": key + "/" + relative, "in_dep_info": False, "in_image": False})
    require(not any(f.suffix.lower() in ext for f in (ROOT/"assets").rglob("*")), "Review application fonts")
    require(b"Segoe UI" in data or "Segoe UI".encode("utf-16-le") in data, "Review Windows font policy")
    icu_inputs = {key: len(set(p for p in u.files if p.suffix == ".data"))
                  for key, u in graph.external.items() if u.meta["name"].startswith("icu_")
                  and u.meta["name"].endswith("_data")}
    require(icu_inputs and all(icu_inputs.values()), "Review ICU data licenses")
    package_inputs = reviewed_inputs(graph)

    summary = [
        f"Lucide {provenance['version']} and Feather   |   ISC and MIT   [ {label} ]",
        "    https://github.com/lucide-icons/lucide",
        "    The embedded GPUI Kit SVG collection includes Lucide and custom icons.",
        "    GPUI Kit code and its inline vector assets are covered by Apache-2.0.",
        "    Direct3D shaders are built from GPUI's packaged HLSL source.",
        f"SQLite {version}   |   Public domain   [ {sqlite_label} ]",
        "    https://sqlite.org/copyright.html",
        "IANA time zone data via jiff-tzdb   |   Public domain",
        "    https://data.iana.org/time-zones/tzdb/LICENSE",
        "Unicode data   |   See the ICU4X and Unicode package notices below.",
        "ONNX identity tensor model   |   Included in the ort package.",
        "Standard algorithm identifiers   |   Included in rustls-pki-types.",
        "OCR engines and recognition models are separate optional downloads.",
        "Windows fonts   |   Supplied by the operating system.",
        "AccessKit Windows   |   Local modifications to UI Automation provider retirement.",
        "    See the accesskit_windows entry, including Chromium notices.",
    ]
    summary.extend(backend_changes(book))
    result = {
        "svg_documents": [{"sha256": h, "sources": names} for h, names in sorted(found.items())],
        "lucide": {**provenance, "licenses": ["ISC","MIT"], "notice": label},
        "sqlite": {"version": version, "source_id": identifier, "amalgamation_sha256": sha(source),
                   "bundled": True, "license": "public domain", "notice": sqlite_label},
        "fonts": {"uses_windows_text_system": True, "shipped_fonts": [],
                  "verified_exclusions": sorted(fonts, key=lambda x: x["file"])},
        "d3d11": {"compiler_inputs": len(shaders), "linked": linked},
        "iana": tz, "icu4x_inputs": icu_inputs,
        "reviewed_package_inputs": package_inputs,
        "excluded_sources": [
            "SQLCipher is not enabled in the locked SQLite binding.",
            "Test-only html5lib/xml5lib fixture data and TIFF test images are not application assets.",
        ],
    }
    return result, summary
