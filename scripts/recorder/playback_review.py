"""Repeat the independent file decode before combining playback sessions."""
import argparse
from collections import Counter
import json
import math
import sys

from playback_meter import ROOT, regular, require, review


def matrix(rows):
    require(len(rows) == 37 and len({r["run"] for r in rows}) == 37 and
            len({r["trace"] for r in rows}) == 37 and len({r["binary"] for r in rows}) == 1,
            "identity or repeated session")
    gains = []
    for dpi in (96,120):
        for fps in (30,60):
            group = [r for r in rows if r["dpi"]==dpi and r["fps"]==fps and r["profile"]!="long"]
            require(Counter(r["profile"] for r in group) ==
                    Counter(silent=2,clock=3,mute=1,remove=1,original=1,half=1), "short matrix")
            pair = {r["profile"]:r["sound"]["median_rms"] for r in group
                    if r["profile"] in ("original","half")}
            require(all(len(s)==2 and all(math.isfinite(v) and v > 0 for v in s)
                        for s in pair.values()), "channel levels")
            gain = [b/a for a,b in zip(pair["original"],pair["half"],strict=True)]
            require(all(abs(g-.5)<.055 for g in gain), "half-volume preview")
            gains.append(dict(fps=fps,dpi=dpi,ratio=gain))
    sessions = []
    for row in rows:
        mode=row["profile"]
        sound=row["sound"]
        intervals=row["process_meter"]
        require(intervals[2] == 0 and intervals[4] < intervals[5], "discontinuous process stream")
        if mode in ("long","clock"):
            checks=sound["calibration"]
            span=(checks[0]["first"],checks[1]["last"])
            require(span[0] < intervals[4] and intervals[5] < span[1] and
                    sound["pairs"]==(300 if mode=="long" else 2), "synchronization series")
        else:
            span=(intervals[4],intervals[5])
            require(sound["pairs"] == int(mode in ("original","half")), "playback policy")
        sessions.append(span)
    ordered=sorted(sessions)
    require(all(a[1]<b[0] for a,b in zip(ordered,ordered[1:])), "overlapping playback observations")
    long = [r for r in rows if r["profile"]=="long"]
    require(len(long)==1 and long[0]["fps"]==60, "ten-minute run")
    brief = [r["sound"] for r in rows if r["profile"]=="clock"]
    lengthy=long[0]["sound"]
    raw=max(s["raw_peak_ms"] for s in brief)
    corrected=max(s["adjusted_upper_ms"] for s in brief)
    return dict(binary=rows[0]["binary"],runs=[r["run"] for r in rows],gain=gains,
                short_raw_ms=raw,short_upper_ms=corrected,
                long_raw_ms=lengthy["raw_peak_ms"],long_upper_ms=lengthy["adjusted_upper_ms"],
                long_raw_drift_ms=lengthy["raw_drift_ms"],long_drift_upper_ms=lengthy["drift_upper_ms"],
                raw_limits=(raw<=50 and lengthy["raw_peak_ms"]<=50 and abs(lengthy["raw_drift_ms"])<=20),
                calibrated_limits=(corrected<=50 and lengthy["adjusted_upper_ms"]<=50
                                   and lengthy["drift_upper_ms"]<=20),
                physical_sync_measured=False)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("session",nargs=37)
    args=parser.parse_args()
    require(len(set(args.session))==37,"repeated input")
    results=[]
    for session in args.session:
        result=review(session)
        cached=regular(ROOT/"playback"/session/"review.json")
        require(json.loads(cached.read_bytes())==result,"review differs from replay")
        results.append(result)
    summary=matrix(results)
    print(json.dumps(summary,allow_nan=False,sort_keys=True))
    require(summary["calibrated_limits"],"calibrated synchronization")
    require(summary["raw_limits"],"raw synchronization")


if __name__=="__main__":
    try:
        main()
    except AssertionError as e:
        sys.exit("Rejected: "+str(e))
    except Exception as e:
        sys.exit("Incomplete: "+type(e).__name__)
