"""Read-only source checks and synthetic controls. No Cargo, media process or window."""
import ast
from copy import deepcopy
from pathlib import Path
import subprocess
import sys
import tomllib

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0,str(HERE))
import prepare as p
from measure import extent, order, source_ids
from review import (COLOR, FINAL, PAUSED, STAGES, assess, cases, hd_pixels, metadata, pixels, quality,
                    resource_cost, startup_cost, stop_parts, validate)


def source():
    for script in HERE.glob("*.py"):
        ast.parse(script.read_text("utf-8"))
    generated, changes = p.modules()
    assert changes.count("--- rc.18/") == 3 and "CreateForMonitor(" not in generated["recording_capture.rs"]
    for name in ("screen_recording/encoder.rs", "screen_recording/diagnostics.rs", "recording_pixels.rs",
                 "screen_recording/audio.rs", "screen_capture/arrival.rs", "screen_capture/activation.rs",
                 "screen_capture/runtime.rs"):
        assert generated[name].encode() == p.original(p.PLATFORM+name, p.BLOBS[name])
    name = "screen_recording/mod.rs"
    job = p.original(p.PLATFORM+name, p.BLOBS[name]).decode().splitlines(keepends=True)
    for first,last in ((319,564),(566,1044),(1054,1090),(1155,1155),(1219,1278)):
        assert "".join(job[first-1:last]) in generated[name]
    for name in ("screen_capture/capture.rs","recording_capture.rs","screen_recording/mod.rs"):
        subprocess.run(["rustfmt","--edition","2024","--config","skip_children=true","--emit","stdout"],
                       input=generated[name].encode(), stdout=subprocess.DEVNULL, check=True)
    subprocess.run(["rustfmt","--edition","2024","--config","skip_children=true","--check",
                    str(HERE/"sample.rs.in"),str(HERE/"adapters.rs.in"),str(HERE/"accounting.rs.in")], check=True)
    doc = tomllib.loads(p.manifest(p.BASE / "isolated" / "project"))
    for module in ("lexift-recorder","lexift-media"):
        assert doc["dependencies"][module]["features"] == ["native-tests"]
    for name,feature in p.GPU.items():
        variant = tomllib.loads(p.manifest(p.BASE / "isolated" / "project", name))
        assert variant["dependencies"]["lexift-recorder"].pop("features")==["native-tests",feature]
        variant["dependencies"]["lexift-recorder"]["features"]=["native-tests"]
        assert variant==doc
    isolated = p.BASE / "isolated" / "project"
    soft = tomllib.loads(p.manifest(isolated, "warp"))
    assert soft["dependencies"]["lexift-recorder"].pop("path") == "recorder"
    soft["dependencies"]["lexift-recorder"]["path"] = doc["dependencies"]["lexift-recorder"]["path"]
    assert soft == doc
    recorder = tomllib.loads(p.warp_manifest(isolated))
    assert recorder["package"]["publish"] is False
    assert recorder["features"]["heap-stats"] == ["native-tests", "lexift-platform/native-tests"]
    assert "lexift-platform" not in recorder["dependencies"]
    assert recorder["target"]["cfg(windows)"]["dependencies"]["lexift-worker"]["path"].endswith("/crates/worker")
    assert "crates/worker" in p.ACTUAL
    assert recorder["target"]["cfg(windows)"]["dev-dependencies"]["lexift-platform"]["path"].endswith("/crates/platform")
    assert "Win32_System_JobObjects" in doc["dependencies"]["windows"]["features"]
    assert "Win32_System_JobObjects" not in p.manifest(isolated, accounting=False)
    assert "Win32_System_WindowsProgramming" in doc["dependencies"]["windows"]["features"]
    assert "Win32_System_WindowsProgramming" not in p.manifest(isolated, cycles=False)
    cap = p.checked(p.ROOT / "crates/recorder/src/windows/capture.rs").read_text("utf-8")
    software = p.warp_reader(cap)
    assert "D3D_DRIVER_TYPE_HARDWARE" not in software and software.count("D3D_DRIVER_TYPE_WARP") == 2
    assert "EnumAdapterByGpuPreference" not in software and "let preferred = minimum_power();" in software
    assert "prefer_then_default(preferred.as_deref(), open)?" in software
    assert "DXGI_ADAPTER_FLAG_SOFTWARE" in software and "DXGI_ADAPTER_FLAG_REMOTE" in software
    assert '#[cfg(any(not(feature = "native-tests"), feature = "adapter-profile", debug_assertions))]' in software
    assert "CreateForWindow(super::guarded::window(info.rcMonitor)?)" in software
    for bad in (cap.replace("super::guarded::window", "never"), cap.replace("D3D_DRIVER_TYPE_HARDWARE", "other"),
                cap.replace("let dxgi: IDXGIDevice", "let other: IDXGIDevice"),
                cap.replace("EnumAdapterByGpuPreference", "changed"),
                cap.replace("let preferred = minimum_power();", "let preferred = None;"),
                cap.replace("preferred.as_deref()", "None"),
                cap.replace("on_selected()?;", "on_selected().ok();"),
                cap.replace("on_selected()?;", "").replace("let preferred = minimum_power();",
                                                          "on_selected()?; let preferred = minimum_power();"),
                cap.replace("EnumAdapterByGpuPreference", "CreateForMonitor_EnumAdapterByGpuPreference"),
                cap + "\n// EnumAdapterByGpuPreference", software):
        try:
            p.warp_reader(bad)
        except ValueError:
            continue
        raise AssertionError("bad private driver preparation accepted")
    assert doc["package"]["name"] == "lexift-r10-isolated"
    sample = p.checked(HERE / "sample.rs.in").read_text("utf-8")
    assert sample.count("SendMessageTimeoutW(") == 1
    assert sample.count('#![windows_subsystem = "windows"]') == 1
    pe = bytearray(192)
    pe[:2], pe[60], pe[80:86] = b"MZ", 80, b"PE\0\0\x64\x86"
    pe[100], pe[104:106], pe[172] = 240, b"\x0b\x02", 2
    assert p.gui_header(pe) and not p.gui_header(pe[:173])
    for offset in (0, 60, 80, 84, 100, 104, 172):
        broken = pe.copy()
        broken[offset] = 3
        assert not p.gui_header(broken)


def rows(mode, run, backend=None):
    result = []
    w, h = extent(mode)
    for i, (dpi,fps,kind,moving) in enumerate(cases(mode),1):
        count = fps*22//10
        item = dict(clip=i,dpi=dpi,fps=fps,quality=kind,moving=moving,frames=count,duration_us=2200000,
                    target_bps=(8000000 if kind=="Standard" else 12000000)*w*h*fps//(1920*1080*30),
                    source_frames=count,updates=count if moving else 2,audio_samples=0,prepare_us=2000+run,
                    started_notice_us=10000,finished_notice_us=50000,submitted_us=30000,encoded_us=100000,
                    sealed_us=40000,finalize_us=15000,**{k:1 for k in STAGES})
        if backend is not None:
            samples = []
            for n, offset in enumerate((0, 50000, 2250000, 2350000)):
                t = i*3000000+offset
                child = backend == "next"
                samples.append(dict(at_us=t, user_ticks=7*t, kernel_ticks=3*t, terminated=0, job_peak=4000000,
                                    processes=i+int(n>0) if child else 1, active=1+int(child and n in (1,2))))
            item["cost"] = dict(extent=[w,h], samples=samples)
            if child:
                item["cost"]["stop_us"] = [17000,20000,22000,37000,39000]
        result.append(item)
    return validate(result,mode,backend)


def job_controls():
    bad = []
    for mode in ("CostSmoke", "CostMatrix", "HdSmoke", "HdMatrix"):
        assert order(mode) == order("Matrix" if mode.endswith("Matrix") else "Smoke")
        assert extent(mode) == ((1920,1080) if mode.startswith("Hd") else (640,360))
        for backend in ("rc18", "next"):
            values = rows(mode, 1, backend)
            assert resource_cost(values[0]) == dict(total_cpu_ms=2350, record_cpu_pct=100, job_peak_bytes=4000000)
            bad.append((values, mode, "next" if backend == "rc18" else "rc18"))
            if backend == "next":
                assert list(stop_parts(values[0]).values()) == [17000,3000,2000,15000,2000,1000]
                older = deepcopy(values)
                for item in older:
                    item["cost"].pop("stop_us")
                validate(older, mode, backend, checkpoints=False)
                bad.append((older, mode, backend))
                for timing in ([True]*5, [0]*4, [17,18,19,15019,40001], [17,11,19,15019,39000],
                               [17,18,19,15017,39000], [-1,18,19,15019,39000]):
                    faulty = deepcopy(values[0])
                    faulty["cost"]["stop_us"] = timing
                    bad.append(([faulty,*values[1:]],mode,backend))
            for index, field, fault in ((0,"active",0),(1,"at_us",0),(1,"kernel_ticks",0),
                                        (2,"user_ticks",False),(3,"terminated",1),
                                        (1,"processes",5),(2,"job_peak",0),(2,"at_us",3050001)):
                copy = deepcopy(values[:1])
                copy[0]["cost"]["samples"][index][field] = fault
                bad.append((copy+values[1:], mode, backend))
            wrong = deepcopy(values[0])
            wrong["cost"]["extent"] = [0,0]
            bad.append(([wrong, *values[1:]], mode, backend))
    for values, mode, backend in bad:
        try:
            validate(values, mode, backend)
        except (AssertionError, ValueError):
            continue
        raise AssertionError("invalid job accounting accepted")
    return len(bad)


def cycle_controls():
    mode = "CostSmoke"
    negative = []
    for backend in ("rc18","next"):
        current = rows(mode, 1, backend)
        for row in current:
            for point in row["cost"]["samples"]:
                point.update(host_cycles=point["at_us"]*2,
                             worker_cycles=point["at_us"]*3 if point["active"]==2 else 0)
        validate(current, mode, backend, cycles=True)
        cost = resource_cost(current[0])
        assert cost["host_cycles"] == 4400000
        assert cost["worker_cycles"] == (6600000 if backend=="next" else 0)
        for pos, field, value in ((1,"host_cycles",0),(3,"worker_cycles",111),
                                  (1,"worker_cycles",0 if backend=="next" else 111),
                                  (2,"host_cycles",6100000), (2,"worker_cycles",9150000),
                                  (0,"host_cycles",True),(3,"host_cycles",22)):
            broken = deepcopy(current[0])
            broken["cost"]["samples"][pos][field] = value
            negative.append(([broken,*current[1:]],backend))
        unread = deepcopy(current)
        samples = unread[0]["cost"]["samples"]
        for key in ("kernel_ticks","user_ticks"):
            samples[2][key] = samples[1][key]
        gaps = []
        validate(unread, mode, backend, cycles=True, gaps=gaps)
        assert gaps == [1] and resource_cost(unread[0])["record_cpu_pct"] is None
        negative.append((unread,backend))
    for data,backend in negative:
        try:
            validate(data,mode,backend,cycles=True)
        except (ValueError,AssertionError):
            continue
        raise AssertionError("invalid cycles or missing CPU accepted")
    return len(negative)


def oracle():
    assert source_ids(b"ready 1123 2342\r\n") == ["1123","2342"]
    assert len(cases("Matrix")) == 82 and order("Matrix") == ["rc18","next","next","rc18"]
    assert len(cases("Smoke")) == 10 and order("Smoke") == ["rc18","next"]
    early = rows("Smoke",0)
    dynamic, still = early[0], early[-2]
    marker = np.arange(66)*6
    marker[-1] = FINAL
    static = np.full(66,12345)
    static[-1] = FINAL
    assert quality(marker,dynamic) == 30 and quality(static,still) == 0
    img = np.zeros((1,45,155,3),np.uint8)
    img[:,6,6] = 255
    img[:,27,[53,86,117,140]] = [[255,0,0],[0,255,0],[0,0,255],[51,85,170]]
    identity, residual = pixels(img)
    assert identity.tolist() == [1] and residual.tolist() == [0]
    full = np.full((1,270,480,3), [51,85,170], np.uint8)
    full[:, :45, :155] = img
    assert hd_pixels(full)[0].tolist() == [1]
    full[:,265,475] = 0
    corrupt = img.copy()
    corrupt[:,6,6] = 128
    wrong_color = img.copy()
    wrong_color[:,27,53] = 0
    track = dict(codec_type="video",codec_name="h264",profile="High",pix_fmt="yuv420p",width=640,
                 height=360,**COLOR,time_base="1/30000",avg_frame_rate="30",nb_frames="66",duration="2.2",bit_rate="500000")
    pts = [dict(pts=i*1000, **COLOR) for i in range(66)]
    assert metadata([track],pts,dynamic) == 500000
    hd = rows("HdSmoke", 0, "next")[0]
    assert metadata([dict(track,width=1920,height=1080)],pts,hd) == 500000
    rounds = []
    for i in range(4):
        samples = rows("Matrix",i)
        for row in samples:
            row.update(rate=row["fps"],prepare_plus_encoded_us=102000,decode_s=1.0,
                       patch_mae=2.3,actual_bps=300000)
            if i in (1,2):
                row["encoded_us"] = 110000
        rounds.append(samples)
    gates = assess("Matrix",rounds)["gates"]
    assert gates["status"] == "passed" and len(gates["groups"]) == 8
    assert all(g["count"] == 20 for g in gates["groups"].values())
    for i in (1,2):
        for row in rounds[i][:10]:
            row["encoded_us"] += 1
    failed = assess("Matrix",rounds)["gates"]
    assert failed["status"] == "failed" and "96-30-Standard" in failed["failed"]
    # Same sums despite inverted tails. Adding the column P95s would fail.
    base = [dict(prepare_us=100, encoded_us=100)]*20
    edge = [dict(prepare_us=200, encoded_us=20), dict(prepare_us=20, encoded_us=200)]*10
    assert startup_cost(edge, base, True)["passed"] is True
    assert startup_cost(edge[:19], base[:19], True)["passed"] is None
    assert startup_cost(edge, base, False)["passed"] is None
    assert startup_cost([dict(prepare_us=121, encoded_us=100)]*20, base, True)["passed"] is False
    # A single rate/quality group with extra startup must remain visible
    # when all separate timing gates still pass.
    isolated = deepcopy(rounds)
    for n in (1, 2):
        for index,item in enumerate(isolated[n]):
            item["encoded_us"] = 100000
            if index < 10:
                item["prepare_us"] = 20000+n
            item["prepare_plus_encoded_us"] = item["prepare_us"]+item["encoded_us"]
    finding = assess("Matrix", isolated)
    assert not finding["gates"]["failed"]
    assert "96-30-Standard" in finding["prepare_plus_encoded"]["failed"]
    negatives = [
        lambda: startup_cost(edge, base[:1], True),
        lambda: hd_pixels(full), lambda: hd_pixels(img), lambda: metadata([track],pts,hd),
        lambda: validate(early, "CostSmoke","next"),
        lambda: source_ids(b"ready 1 1\n"),lambda: source_ids(b"ready 0001 2\n"),
        lambda: source_ids(b"ready 0 1\n"),lambda: source_ids(b"ready 1 2 3\n"),
        lambda: order("any"), lambda: p.identifier("../old"),
        lambda: p.edit("a\nb\n",[(1,2,"Z"),(2,2,"X")]),
        lambda: validate(early[:-1],"Smoke"),lambda: validate(early[::-1],"Smoke"),
        lambda: validate([dict(dynamic,audio_samples=1),*early[1:]],"Smoke"),
        lambda: validate([dict(dynamic,encoded_us=0),*early[1:]],"Smoke"),
        lambda: validate([dict(dynamic,dpi=120),*early[1:]],"Smoke"),
        lambda: validate([dict(dynamic,fps=60),*early[1:]],"Smoke"),
        lambda: validate([dict(dynamic,quality="High"),*early[1:]],"Smoke"),
        lambda: pixels(corrupt), lambda: pixels(wrong_color),
        lambda: quality(marker[:-1],dynamic), lambda: quality(marker,still),lambda: quality(static,dynamic),
        lambda: quality(np.r_[PAUSED,marker[1:]],dynamic),lambda: quality(np.r_[FINAL,marker[1:]],dynamic),
        lambda: quality(np.r_[marker[:-2],marker[-3],marker[-4],FINAL][1:],dynamic),
        lambda: quality(marker,dict(dynamic,updates=1)),lambda: quality(np.r_[marker[:-1],0],dynamic),
        lambda: metadata([track,dict(codec_type="audio")],pts,dynamic),
        lambda: metadata([dict(track,width=638)],pts,dynamic),
        lambda: metadata([dict(track,avg_frame_rate="60")],pts,dynamic),
        lambda: metadata([dict(track,duration="3")],pts,dynamic),
        lambda: metadata([track],pts[:-1],dynamic),
        lambda: metadata([track],[dict(pts[0],pts=200),*pts[1:]],dynamic),
        lambda: metadata([track],[dict(pts[0],color_space="smpte170m"),*pts[1:]],dynamic),
        lambda: assess("Matrix",rounds[:2]),lambda: assess("Matrix",[rounds[0],*rounds[:3]]),
    ]
    for i, action in enumerate(negatives):
        try:
            action()
        except (AssertionError,ValueError):
            continue
        raise AssertionError(f"missed control {i}")
    return len(negatives)+job_controls()+cycle_controls()


if __name__ == "__main__":
    source()
    print(f"pinned adapter source and templates checked, {oracle()} synthetic negative controls")
