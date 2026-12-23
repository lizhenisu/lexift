"""Read-only source checks and synthetic controls. No Cargo, media process or window."""
import ast
from pathlib import Path
import subprocess
import sys
import tomllib

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0,str(HERE))
import prepare as p
from measure import order, source_ids
from review import (COLOR, FINAL, PAUSED, STAGES, assess, cases, metadata, pixels, quality, validate)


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
                    str(HERE/"sample.rs.in"),str(HERE/"adapters.rs.in")], check=True)
    doc = tomllib.loads(p.manifest(p.BASE / "isolated" / "project"))
    for module in ("lexift-recorder","lexift-media"):
        assert doc["dependencies"][module]["features"] == ["native-tests"]
    assert doc["package"]["name"] == "lexift-r10-isolated"
    assert p.checked(HERE / "sample.rs.in").read_text("utf-8").count("SendMessageTimeoutW(") == 1


def rows(mode, run):
    result = []
    for i, (dpi,fps,kind,moving) in enumerate(cases(mode),1):
        count = fps*22//10
        item = dict(clip=i,dpi=dpi,fps=fps,quality=kind,moving=moving,frames=count,duration_us=2200000,
                    target_bps=(8000000 if kind=="Standard" else 12000000)*640*360*fps//(1920*1080*30),
                    source_frames=count,updates=count if moving else 2,audio_samples=0,prepare_us=2000+run,
                    started_notice_us=10000,finished_notice_us=50000,submitted_us=30000,encoded_us=100000,
                    sealed_us=40000,finalize_us=15000,**{k:1 for k in STAGES})
        result.append(item)
    return validate(result,mode)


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
    corrupt = img.copy()
    corrupt[:,6,6] = 128
    wrong_color = img.copy()
    wrong_color[:,27,53] = 0
    track = dict(codec_type="video",codec_name="h264",profile="High",pix_fmt="yuv420p",width=640,
                 height=360,**COLOR,time_base="1/30000",avg_frame_rate="30",nb_frames="66",duration="2.2",bit_rate="500000")
    pts = [dict(pts=i*1000, **COLOR) for i in range(66)]
    assert metadata([track],pts,dynamic) == 500000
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
    negatives = [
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
    return len(negatives)


if __name__ == "__main__":
    source()
    print(f"pinned adapter source and templates checked, {oracle()} synthetic negative controls")
