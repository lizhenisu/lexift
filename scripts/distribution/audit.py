"""Offline package audit. Never launch the executable or compile any Cargo target."""
from __future__ import annotations

import argparse
import datetime as dt
import json
import os
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from graph import AuditError, Graph, OUT, ROOT, TRIPLE, require, sha
from notices import Notices
from assets import inspect_assets, reviewed_inputs
from pe import analyze, OCR_FILES


def json_bytes(data):
    return (json.dumps(data, ensure_ascii=False, sort_keys=True, indent=2) + "\n").encode()


def check_safe(blob):
    text = blob.decode("utf-8-sig")
    for path in [str(ROOT), os.environ.get("USERPROFILE", "")]:
        if path:
            require(all(token.casefold() not in text.casefold()
                        for token in [path, path.replace("\\","/"), path.replace("\\","\\\\")]),
                    "Generated evidence would contain local paths")
    require(not re.search(r"(?i)\b[A-Z]:[\\/]+(?:users|documents and settings)[\\/]+", text),
            "Generated evidence would contain profile names")


def load_ocr_dependencies():
    data = json.loads((ROOT/"crates/ocr/src/assets.json").read_text("utf-8"))
    rows = [row for row in data["files"] if row["name"].lower().endswith(".dll")]
    require(len(rows) == len(OCR_FILES) and {row["name"] for row in rows} == OCR_FILES
            and all(re.fullmatch(r"[0-9a-f]{64}", row["sha256"]) and row["bytes"] > 0 for row in rows),
            "Review optional OCR runtime catalog")
    return {"bundled": False, "version": data["version"], "runtime": rows}


def audit(binary, expected, winver, helper, helper_digest, helper_version):
    data = binary.read_bytes()
    digest = sha(data)
    require(digest == expected.lower(), "EXE digest does not match -ExpectedSha256")
    graph = Graph(binary, digest)
    pe = analyze(data, winver, graph.app.meta["version"])
    ocr = load_ocr_dependencies()
    notices = Notices(graph, data)
    notices.packages()
    deploy = None
    deployment_issues = []
    if helper is not None:
        image = helper.read_bytes()
        digest2 = sha(image)
        require(helper_digest and digest2 == helper_digest.lower(), "Helper digest mismatch")
        deploy_graph = Graph(helper, digest2, "lexift-deploy")
        require(deploy_graph.app.meta["version"] == graph.app.meta["version"], "Helper version mismatch")
        helper_pe = analyze(image, helper_version, deploy_graph.app.meta["version"], helper=True)
        helper_book = Notices(deploy_graph, image)
        helper_book.packages()
        notices.include_helper(helper_book)
        deploy = {
            "file": helper.name, "sha256": digest2.upper(), "bytes": len(image),
            "package_version": deploy_graph.app.meta["version"], "pe": helper_pe,
            "root_fingerprint": f"{deploy_graph.fingerprint:016x}",
            "target_features": deploy_graph.app.features,
            "reviewed_package_inputs": reviewed_inputs(deploy_graph, helper=True),
            "static_crt_requested": deploy_graph.static,
            "third_party": len(deploy_graph.external),
            "procedure_macros_excluded": sorted(deploy_graph.procs),
            "dependencies": helper_book.deps,
            "extra_packages": sorted(set(deploy_graph.external) - set(graph.external)),
        }
        deployment_issues = ["Installer helper. " + s for s in helper_pe["issues"]]
        if not deploy_graph.static:
            deployment_issues.append("Installer helper requires +crt-static")
    assets, supplement = inspect_assets(notices, data)
    assets["optional_ocr"] = ocr
    content = notices.render(supplement)
    notices_blob = content.replace("\n", "\r\n").encode("utf-8-sig")
    package_blob = json_bytes(notices.deps)
    problems = list(pe["issues"]) + deployment_issues
    if not graph.static:
        problems.append("Release fingerprint does not contain +crt-static")
    result = {
        "status": "failed" if problems else "passed",
        "binary": {"file": binary.name, "sha256": digest.upper(), "bytes": len(data)},
        "issues": problems,
        "cargo": {
            "target": TRIPLE, "profile": "release", "static_crt_requested": graph.static,
            "lock_sha256": sha((ROOT/"Cargo.lock").read_bytes()),
            "compiler": notices.rust_version, "compiler_commit": notices.rust_commit,
            "root_fingerprint": f"{graph.fingerprint:016x}",
            "target_features": graph.app.features, "third_party": len(graph.external),
            "procedure_macros_excluded": sorted(graph.procs),
            "workspace": {k: graph.edges[k] for k,u in graph.units.items() if u.workspace},
            "verified_with": "cargo tree --locked --offline --target x86_64-pc-windows-msvc -p lexift-next -e normal,no-proc-macro",
        },
        "notices": {
            "file": "THIRD-PARTY-NOTICES.txt", "sha256": sha(notices_blob), "bytes": len(notices_blob),
            "documents": len(notices.texts), "supplemental_reviews": notices.exceptions,
            "dependencies_sha256": sha(package_blob),
            "rust_library_notices": "Complete rustup COPYRIGHT-library.html converted to text, including cross-platform notices.",
        },
        "pe": pe, "assets": assets, "installer_helper": deploy,
        "scope": [
            "Exact Cargo target graph cross-checked independently. Dead-code elimination can remove parts of a package.",
            "PE imports and recognizable DLL literals are static evidence. Runtime loading and clean-machine behavior need native tests.",
            "Only the named executables are analyzed. The installer engine and external files require independent review.",
        ],
    }
    reports = {
        "THIRD-PARTY-NOTICES.txt": notices_blob,
        "dependencies.json": package_blob,
        "audit.json": json_bytes(result),
    }
    for blob in reports.values():
        check_safe(blob)
    require(sha(binary.read_bytes()) == digest, "The executable changed during the audit")
    if helper:
        require(sha(helper.read_bytes()) == digest2, "Helper changed during audit")
    # Preserve failed observations as well as the passing evidence. The top
    # level only refers to a fully written set, with audit.json published last.
    run_id = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ") + "-" + digest[:12]
    folder = OUT / run_id
    folder.mkdir(parents=True)
    for name, blob in reports.items():
        (folder / name).write_bytes(blob)
        staged = OUT / ("." + run_id + "-" + name)
        staged.write_bytes(blob)
        staged.replace(OUT / name)
    print(f"Evidence target/m7/legal/{run_id}")
    print(f"{len(graph.external)} third-party Rust packages, {len(notices.texts)} notice texts, "
          f"{len(assets['svg_documents'])} distinct SVG bodies, {pe['direct_import_count']} direct DLL imports.")
    print(f"THIRD-PARTY-NOTICES.txt SHA256 {sha(notices_blob).upper()}")
    if deploy:
        print(f"Installer helper. {deploy['third_party']} packages, {len(deploy['extra_packages'])} additional packages.")
    for problem in problems:
        print("Blocked. " + problem)
    return 1 if problems else 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--expected", required=True)
    parser.add_argument("--version", required=True, help="Selected non-path fields from FileVersionInfo")
    parser.add_argument("--helper", type=Path)
    parser.add_argument("--helper-sha")
    parser.add_argument("--helper-version", default="{}")
    args = parser.parse_args()
    try:
        require(bool(args.helper) == bool(args.helper_sha), "Specify both helper arguments")
        raise SystemExit(audit(args.binary.resolve(), args.expected, json.loads(args.version),
                               args.helper, args.helper_sha, json.loads(args.helper_version)))
    except AuditError as exc:
        print("Audit stopped. " + str(exc), file=sys.stderr)
    except Exception as exc:
        # Do not leak exception text or machine-specific paths into CI output.
        frame = exc.__traceback__
        while frame.tb_next:
            frame = frame.tb_next
        print(f"Audit stopped. {type(exc).__name__} in {frame.tb_frame.f_code.co_name} "
              f"at line {frame.tb_lineno}.", file=sys.stderr)
    raise SystemExit(2)
