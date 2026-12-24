"""Build the image-only rc.18 comparison with the locked private Cargo cache."""
from pathlib import Path
import json
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build
from archive import BASE, COMMIT, HERE, ROOT, TAG, TOOLCHAIN, confined, digest, environment, prepare, require
from patch import APP, apply, once, region

BINARY = "lexift-image-rc18.exe"
INPUTS = (*build.INPUTS, "build_images.py", "image.rs.in")
JOBS = 2


def install(source):
    changed = apply(source)

    def patch(name, transform):
        path = confined(source / name)
        text = path.read_text("utf8")
        updated = transform(text)
        require(text != updated, "missing image fixture change")
        path.write_text(updated, encoding="utf8", newline="\n")
        if name not in changed:
            changed.append(name)

    def manifest(text):
        text = once(text, 'name = "lexift-coexist-rc18"', 'name = "lexift-image-rc18"')
        return once(text, build.BINARY, BINARY)

    def fixture(text):
        text = once(text, build.BINARY, BINARY)
        text = once(text, "    let store = FileSettingsStore::new(&path);",
                    "    verify(!path.try_exists()?)?;\n    let mode = scenario()?;\n"
                    "    let store = FileSettingsStore::new(&path);")
        text = once(text, "theme: ThemePreference::Dark,",
                    "theme: mode.theme,\n            ui_language: mode.language,")
        return text + (HERE / "image.rs.in").read_text("utf8")

    def bootstrap(text):
        text = once(text, ".with_screenshot(None)", ".with_screenshot(Some(crate::fixture::images()))")
        text = once(text, "    controller.dispatch(lexift_core::AppEvent::Started);",
                    "    controller.dispatch(lexift_core::AppEvent::Started);\n"
                    "    crate::fixture::open_image(&controller)?;")
        return once(text, "|point| lexift_platform::set_screenshot_cursor_position(point).is_ok()", "|_| false")

    def restricted(text):
        # The two image routes use the normal ImageImport, ImageHistory and
        # PinnedImage commands. No screenshot or recording request is accepted.
        return region(text, "            AppCommand::Screenshot(command) => {",
                      "            AppCommand::AnnotationExport(command) => {",
                      "            AppCommand::Screenshot(_) => {},\n")

    patch("crates/lexift-app/Cargo.toml", manifest)
    patch(f"{APP}/fixture.rs", fixture)
    patch(f"{APP}/bootstrap.rs", bootstrap)
    patch(f"{APP}/controller.rs", restricted)
    return sorted(changed)


def inputs():
    for name in INPUTS:
        path = HERE / name
        require(path.is_file() and path.resolve(strict=True) == path, "untrusted fixture input")
    return {name: digest(HERE / name) for name in INPUTS}


def main():
    receipt = inputs()
    source = prepare()
    changed = install(source)
    files = {name: digest(confined(source / name)) for name in [*changed, "Cargo.lock"]}
    env, cargo = environment()
    log = confined(BASE / f"{source.name}.log")
    print(f"Image comparison {source.name} in target/m7/legacy", flush=True)
    args = [str(cargo), "build", "--release", "--locked", "--offline", "-j", str(JOBS),
            "-p", "lexift-app", "--features", "m1-demo", "--bin", BINARY[:-4]]
    with log.open("x", encoding="utf-8") as out:
        with subprocess.Popen(args, cwd=source, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, encoding="utf8", errors="replace") as proc:
            for line in proc.stdout:
                out.write(line.replace(str(ROOT), "<workspace>").replace(str(Path.home()), "<home>"))
                out.flush()
            require(proc.wait() == 0, "image comparison build failed")
    require(receipt == inputs() and all(digest(confined(source / n)) == h for n, h in files.items()),
            "build inputs changed")
    binary = confined(BASE / "build/release" / BINARY)
    imports = build.verify_imports(binary)
    report = dict(tag=TAG, commit=COMMIT, source=source.name, toolchain=TOOLCHAIN,
                  legacy_sha256=digest(binary), binary=BINARY, patches=files, inputs=receipt,
                  direct_imports_checked=len(imports), offline=True, jobs=JOBS)
    with confined(BASE / f"{source.name}-image.json").open("x", encoding="utf8") as out:
        json.dump(report, out, indent=2)
    print("Verified image fixture", report["legacy_sha256"])


if __name__ == "__main__":
    main()
