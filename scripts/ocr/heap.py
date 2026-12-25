"""Self-only memory probes, never launch the desktop application or use live OCR data."""
import argparse
import io
import json
import os
from pathlib import Path
import re
import stat
from statistics import linear_regression, median
import subprocess
import sys
import uuid

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import quality as Q
from quality import ROOT, require
sys.path.insert(0, str(HERE.parent / "distribution"))
import source

MODES = ("verify", "reuse", "reload", "base", "extend", "hint")
ROUNDS = (100, 1000)
IDLE = (0, 2, 15, 45, 75, 105, 135)
IMAGE = "466b8d1256f7444edb48032d4fa8e18d00e0eb1a1bbe6ad1616c975759dfd3df"
KEYS = ("elapsed_us", "live", "large", "large_count", "heap_used", "heap_commit", "heap_reserve",
        "mem_private", "mem_mapped", "mem_image", "private", "working", "handles", "cpu_100ns")


def fields(line, i, phase):
    parts = line.split(" ")
    require(len(parts) == len(KEYS)+3 and parts[:3] == ["sample", str(i), phase]
            and all(re.fullmatch(r"0|[1-9][0-9]{0,18}", k) for k in parts[3:]), "sample order or size")
    x = dict(zip(KEYS, map(int, parts[3:]), strict=True))
    require(x["live"] > 0 and x["live"] >= x["large"] >= x["large_count"]*4097
            and bool(x["large_count"]) == bool(x["large"]), "allocator counts")
    require(all(x[k] > 0 for k in ("private", "working", "handles")), "process counters")
    heap = [x[k] for k in KEYS[4:7]]
    pages = [x[k] for k in KEYS[7:10]]
    require(not any(heap) or 0 < heap[0] <= heap[1] <= heap[2], "inconsistent heap summary")
    require(not any(pages) or (pages[0] and pages[2]), "incomplete virtual memory summary")
    return x


def trend(values):
    step = len(values)//10
    return dict(first=values[0], last=values[-1], minimum=min(values), peak=max(values),
                blocks=[median(values[i:i+step]) for i in range(0, len(values), step)],
                late_slope=linear_regression(range(5*step), values[-5*step:]).slope)


def audit(data, case, mode, count):
    require(re.fullmatch("[0-9a-f]{32}", case) and mode in MODES and type(count) is int
            and count in ROUNDS, "probe identity")
    tag = f"{case} {mode} {count}"
    require(data.endswith(b"\n") and len(data) <= 512*1024, "truncated measurements")
    lines = data.decode("ascii").splitlines()
    require(len(lines) == count+4+len(IDLE)+(4 if mode == "hint" else 0) and lines[0] == "ready "+tag
            and lines[-1] == "complete "+tag, "probe completion")
    start = fields(lines[1], 0, "start")
    held = fields(lines[count+1], count, "held")
    rows = [fields(lines[i+1+(i == count)], i, mode) for i in range(1, count+1)]
    idle = [fields(lines[count+3+n], t, "idle") for n, t in enumerate(IDLE)]
    after = []
    hint = {}
    if mode == "hint":
        elapsed = re.fullmatch(r"hint ([1-9][0-9]{0,18})", lines[-5])
        require(elapsed, "missing heap hint")
        duration = int(elapsed[1])
        after = [fields(lines[-4+i], t, "after") for i, t in enumerate((0, 2, 15))]
        require((after[0]["elapsed_us"] - idle[-1]["elapsed_us"] + 1)*1000 >= duration
                and after[1]["elapsed_us"] - idle[-1]["elapsed_us"] >= 2_000_000
                and after[2]["elapsed_us"] - idle[-1]["elapsed_us"] >= 15_000_000
                and all(x["elapsed_us"] < y["elapsed_us"] for x, y in zip([idle[-1], *after], after)),
                "hint timing")
        hint = dict(duration_ns=duration, after=after)
    active = [start, *rows[:-1], held, rows[-1]]
    samples = active + idle + after
    require(all(x["elapsed_us"] < y["elapsed_us"] for x, y in zip(active, active[1:])),
            "non-monotone active clock")
    require(all(row["elapsed_us"] >= 1_000_000*t for row, t in zip(idle, IDLE))
            and all(x["elapsed_us"] < y["elapsed_us"] for x, y in zip(idle, idle[1:])), "idle interval")
    require(all(x["cpu_100ns"] <= y["cpu_100ns"] for x, y in zip(samples, samples[1:]))
            and start["cpu_100ns"] < held["cpu_100ns"], "invalid CPU time")
    missing = {}
    for k, group in (("heap_used", KEYS[4:7]), ("mem_private", KEYS[7:10])):
        n = sum(not x[k] for x in samples)
        if n:
            missing[k] = n
            for x in samples:
                x.update(dict.fromkeys(group))
    report = {k: trend([x[k] for x in rows]) for k in KEYS[1:-1] if rows[0][k] is not None}
    return dict(**({"hint": hint} if hint else {}), series=report, start=start, held=held,
                active_us=rows[-1]["elapsed_us"], idle=idle,
                missing_samples=missing, cycles=len(rows), exact_reads=0 if mode == "verify" else 2*count)


def catalogs():
    for spec in ("assets.json", "korean-assets.json"):
        pack = json.loads(source.regular(Q.SOURCE/spec).read_bytes(), object_pairs_hook=Q.unique)
        name = pack["url"].rsplit("/", 1)[-1]
        require(re.fullmatch(r"lexift-ocr-(?:korean-)?v1-windows-x86_64\.zip", name)
                and 0 < pack["bytes"] <= 32*1024*1024, "inventory")
        yield "packages/"+name, pack["bytes"], pack["sha256"]


def prepared(evidence):
    for key, size, expected in catalogs():
        data = evidence.read(key, size)
        require(len(data) == size and Q.sha(data) == expected, "archive identity")
        yield key, data


def initialize(evidence, fixture):
    from PIL import Image
    origin = Q.Evidence(fixture)
    _, labels = Q.fixtures(origin)
    with Image.open(io.BytesIO(origin.read("corpus/one.png"))) as image:
        require(image.size == (520, 64) and image.mode == "RGB" and labels["one"] == "Page 01", "label")
        rgba = image.convert("RGBA").tobytes()
    require(Q.sha(rgba) == IMAGE, "raster fingerprint")
    source.regular(origin.home, folder=True)
    source.regular(evidence.home.parent, folder=True)
    evidence.home.mkdir()
    (evidence.home/"packages").mkdir()
    for key, data in (("one.rgba", rgba), *prepared(origin)):
        source.regular((evidence.home/key).parent, folder=True)
        with (evidence.home/key).open("xb") as dest:
            dest.write(data)
    return Q.digest(origin.hashes)


def inputs():
    # Production source bytes are checked immediately around the build and
    # run. Later audits bind the archived probe, host and output instead.
    scope = ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo", "crates/ocr",
             "crates/platform", "crates/worker", "third_party/accesskit_windows")
    paths = source.git("ls-files", "--cached", "--others", "--exclude-standard", "-z", "--", *scope)
    require(paths.endswith(b"\0"), "build inventory")
    return source.fingerprint(paths[:-1].split(b"\0"))


def controller():
    return Q.digest({name: source.digest(HERE/name) for name in ("quality.py", "heap.py", "heap_probe.rs")}
                    | {"source.py": source.digest(HERE.parent/"distribution/source.py")})


def build(evidence, mode, rounds):
    home = evidence.home
    spec = ("cargo", "build", "--locked", "--offline", "--lib", "--release", "-j2", "-p", "lexift-ocr",
            "-p", "lexift-platform", "--features", "lexift-platform/native-tests",
            "--message-format=json-render-diagnostics")
    cargo = subprocess.run(spec, cwd=ROOT, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                           stderr=subprocess.DEVNULL, check=True, timeout=1200)
    packages = [json.loads(x) for x in cargo.stdout.splitlines()]
    libs = [x for x in packages if x["reason"] == "compiler-artifact"]
    flags = ["rustc", "--edition=2024", "-C", "opt-level=3", "-C", "strip=debuginfo", "-D", "warnings"]
    folders = {Path(f).parent for x in libs for f in x["filenames"] if f.endswith((".rlib", ".dll"))}
    require(all(path.is_relative_to(ROOT/"target/release") for path in folders), "unexpected Cargo target")
    for folder in sorted(folders):
        flags.extend(("-L", "dependency="+str(source.regular(folder, folder=True))))
    for name in ("lexift_ocr", "lexift_platform", "windows_sys"):
        matches = [lib for lib in libs if lib["target"]["name"] == name and
                   (name != "windows_sys" or re.search(r"windows-sys@0\.61\.[0-9]+$", lib["package_id"])
                    and {"Win32_System_ProcessStatus", "Win32_System_Threading"} <= set(lib["features"]))]
        require(len(matches) == 1, "ambiguous Rust library "+name)
        lib = matches[0]
        require(("native-tests" in lib["features"]) == (name == "lexift_platform")
                and lib["profile"]["opt_level"] == "3", "feature or build profile")
        binaries = [f for f in lib["filenames"] if f.endswith(".rlib")]
        require(len(binaries) == 1, "Rust artifact")
        # Cargo hard-links the two package outputs from release/deps.
        # Only consume paths just emitted for this release build.
        path = Path(binaries[0])
        meta = path.lstat()
        require(path.parent in folders and stat.S_ISREG(meta.st_mode) and not
                meta.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT, "library type")
        flags.extend(("--extern", name+"="+str(path)))
    env = dict(os.environ, LEXIFT_PROBE_CASE=home.name, LEXIFT_PROBE_MODE=mode,
               LEXIFT_PROBE_ROUNDS=str(rounds), LEXIFT_PROBE_RASTER=str(source.regular(home/"one.rgba")))
    # Keep raw paths out of long-term reports and compiler errors out of user output.
    binary = home/"heap-test.exe"
    require(not binary.exists(), "pre-existing executable")
    result = subprocess.run([*flags, "-o", binary, HERE/"heap_probe.rs"], cwd=ROOT, env=env,
                            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE,
                            timeout=240)
    if result.returncode:
        print("Probe compiler status", result.returncode, re.findall(r"error\[(E[0-9]+)\]",
              result.stderr.decode("utf-8", "replace")), flush=True)
        raise ValueError("compilation")
    return source.digest(binary)


def review(case, binary):
    e = Q.Evidence(case)
    spec = e.load("build.json")
    require(set(spec) == {"case", "binary", "mode", "rounds", "inputs", "controller", "fixture"}
            and spec["case"] == case and re.fullmatch("[A-F0-9]{64}", binary)
            and spec["binary"] == binary == source.digest(e.home/"heap-test.exe")
            and re.fullmatch("[A-F0-9]{64}", spec["inputs"]) and re.fullmatch("[0-9a-f]{64}", spec["fixture"])
            and re.fullmatch("[0-9a-f]{64}", spec["controller"]), "invalid build receipt")
    require(Q.sha(e.read("one.rgba")) == IMAGE, "changed raster")
    for _ in prepared(e):
        pass
    result = audit(e.read("measures.log", 512*1024), case, spec["mode"], spec["rounds"])
    status = e.load("exit.json")
    require(Q.encoded(status) == Q.encoded(dict(code=0, inputs=spec["inputs"], binary=binary,
                                             controller=spec["controller"])), "process exit or source change")
    return dict(build=spec, measurements=result, evidence_sha256=Q.digest(e.hashes))


def run(fixture, mode, count):
    require(os.name == "nt" and mode in MODES and count in ROUNDS, "Windows only")
    evidence = Q.Evidence(uuid.uuid4().hex)
    home = evidence.home
    print("Case", home.name, mode, count, flush=True)
    fixed = initialize(evidence, fixture)
    before, driver = inputs(), controller()
    binary = build(evidence, mode, count)
    print("Binary", binary, flush=True)
    executable = home/"heap-test.exe"
    source.write(home/"build.json", dict(case=home.name, binary=binary, mode=mode, rounds=count,
                                       controller=driver, inputs=before, fixture=fixed))
    require(inputs() == before and controller() == driver and source.digest(executable) == binary,
            "changed build")
    with (home/"measures.log").open("xb") as log:
        result = subprocess.run([executable], cwd=home, stdin=subprocess.DEVNULL, stdout=log,
                                stderr=subprocess.DEVNULL, timeout=1800)
    source.write(home/"exit.json", dict(code=result.returncode, binary=source.digest(executable),
                                      controller=controller(), inputs=inputs()))
    return review(home.name, binary)


if __name__ == "__main__":
    command = argparse.ArgumentParser(description=__doc__)
    sub = command.add_subparsers(dest="action", required=True)
    submit = sub.add_parser("run")
    submit.add_argument("fixture")
    submit.add_argument("mode", choices=MODES)
    submit.add_argument("--rounds", type=int, choices=ROUNDS, default=1000)
    verify = sub.add_parser("check")
    verify.add_argument("case")
    verify.add_argument("--binary", required=True)
    args = command.parse_args()
    try:
        report = (run(args.fixture, args.mode, args.rounds) if args.action == "run"
                  else review(args.case, args.binary))
        print(Q.encoded(report).decode("ascii"))
    except Q.Invalid as error:
        command.exit(1, "OCR probe rejected: "+str(error)+"\n")
    except (TypeError, ValueError, OSError, KeyError, IndexError, AttributeError, RecursionError,
            subprocess.SubprocessError, ImportError) as error:
        command.exit(1, "OCR probe failed: "+type(error).__name__+"\n")
