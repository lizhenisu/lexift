"""Read-only analysis of the isolated, device-only preparation timeline."""
from datetime import datetime, timezone
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import re
import stat
import sys
from statistics import median

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BASE = ROOT / "target/m14"

# The first eight stages are host work through the start of Command::spawn.
# Switch onto the child's branch until the original READY reaches the pump.
# The last two intervals include validating the extension and host handoff.
PATH = ("controller_checks", "queue", "worker_checks", "media_runtime", "codec_validation",
        "video_buffers", "fixture_identity", "section_job_and_command", "launch_to_worker_entry",
        "worker_parent_auth", "config_read", "config_and_source_checks", "worker_mapping",
        "dpi_and_roi", "winrt_apartment", "monitor_geometry", "d3d11_device", "dxgi_cast",
        "winrt_device", "graphics_capture_load", "staging_texture", "before_ready",
        "ready_delivery", "extension_and_resume", "prepared_notice")
PARALLEL = ("spawn_call", "job_and_image_check", "duplicate_and_pump", "config_write",
            "await_ready_after_write", "reply_before_write_return")


def require(ok,code):
    if not ok:
        raise ValueError(code)


def positive_number(word, zero=False):
    require(re.fullmatch("0|[1-9][0-9]{0,9}",word) and (zero or word!="0"), "counter")
    return int(word)


def combinations():
    for turn in range(3):
        for fps in (30,60):
            for quality in ("Standard","High"):
                for index in (0,1):
                    yield ((96,120)[(index+turn)%2],fps,quality)


def intervals(host,worker):
    require(len(host)==16 and len(worker)==14 and host[0]==0 and host[-1]>0 and
            host[:13]==sorted(host[:13]) and host[13:]==sorted(host[13:]) and host[12]<=host[14]
            and worker==sorted(worker) and host[8]<=worker[0] and host[11]<=worker[2]
            and worker[-1]<=host[13], "cross-process order")
    # Use unrounded ticks for all sums. Do not double count the host's
    # concurrent launch, permission checks, configuration or reply wait.
    critical = host[:9] + worker + host[13:]
    stages = dict(zip(PATH,[b-a for a,b in zip(critical,critical[1:])],strict=True))
    overlap = [host[i+1]-host[i] for i in range(8,12)]
    overlap += [max(0,host[13]-host[12]),max(0,host[12]-host[13])]
    require(sum(stages.values())==host[-1] and min(stages.values())>=0 and
            sum(overlap[:5])-overlap[5]==host[13]-host[8], "non-additive ownership")
    return stages,dict(zip(PARALLEL,overlap,strict=True))


# Controller v2 starts the device before codec setup. Keep the original
# reader for sealed reports, and bind every line to its declared ordering.
PATH_V2 = PATH[:3] + PATH[6:-2] + ("host_after_ready",) + PATH[-2:]
PARALLEL_V2 = PARALLEL[:4] + PATH[3:6] + ("await_ready_after_host", "reply_before_host_return")


def concurrent(host, worker):
    require(len(host) == 16 and len(worker) == 14 and host[0] == 0 and host[-1] > 0 and
            host[:13] == sorted(host[:13]) and host[13:] == sorted(host[13:]) and host[12] <= host[14]
            and worker == sorted(worker) and host[5] <= worker[0] and host[8] <= worker[2]
            and worker[-1] <= host[13], "cross-process order")
    # Producer stages include the time waiting for the configuration. The
    # host can finish allocating buffers either before or after READY. Add
    # only the portion that extends beyond the reader's timestamp.
    critical = host[:6] + worker + [host[13], max(host[12], host[13])] + host[14:]
    stages = dict(zip(PATH_V2, [b-a for a, b in zip(critical, critical[1:])], strict=True))
    overlap = [host[i+1]-host[i] for i in range(5, 12)]
    overlap += [max(0, host[13]-host[12]), max(0, host[12]-host[13])]
    require(sum(stages.values()) == host[-1] and min(stages.values()) >= 0 and
            sum(overlap[:-1])-overlap[-1] == host[13]-host[5] and
            stages["host_after_ready"] == overlap[-1], "non-additive ownership")
    return stages, dict(zip(PARALLEL_V2, overlap, strict=True))


def interruptions(lines):
    require(len(lines) == 4, "missing wait cancellation")
    result = []
    for seq, line in enumerate(lines, 25):
        route = "held" if seq % 2 else "retried"
        dpi = 96 if seq < 27 else 120
        parts = line.split(" ")
        require(len(parts) == 6 and parts[:4] == ["probe", route, str(seq), str(dpi)],
                "unexpected cancellation order")
        prepare, retire = map(positive_number, parts[4:])
        require(prepare <= 3_000_000 and retire <= 1_500_000, "worker release deadline")
        result.append(dict(dpi=dpi, route=route, sequence=seq, prepare_us=prepare, retire_us=retire))
    return result


def parse(lines):
    specs = list(combinations())
    require(lines and lines[0] in ("mode Prepare","mode Prepare baseline","mode Prepare low-power",
                                   "mode Prepare output"), "preparation mode")
    gpu = lines[0].removeprefix("mode Prepare").strip()
    step = 4 if gpu else 3
    require(len(lines) >= 3, "missing handshake")
    controller = "controller-v2" if lines[2].startswith("controller-v2 ") else "controller"
    extra = 4 if controller == "controller-v2" else 0
    require(len(lines)==step*len(specs)+3+extra and
            lines[-2:]==["prepared 24 released 24","passed release"], "retirement evidence")
    if extra:
        interruptions(lines[-6:-2])
    split = concurrent if controller == "controller-v2" else intervals
    rows,seen=[],set()
    for index,(dpi,fps,quality) in enumerate(specs,1):
        pos=1+step*(index-1)
        intro=lines[pos].split(" ")
        require(len(intro)==7 and intro[:5]==["prepare",str(index),str(dpi),str(fps),quality],
                "unexpected preparation case")
        wall,release=map(positive_number,intro[5:])
        readings=[]
        for i,label in enumerate((controller,"producer"),1):
            parts=lines[pos+i].split(" ")
            require(parts[:2]==[label,str(index)], "missing timeline owner")
            readings.append([positive_number(value,True) for value in parts[2:]])
        host,worker=readings
        critical,side=split(host,worker)
        key=tuple(host+worker)
        require(key not in seen and host[-1]<=wall*10+10, "replayed or inconsistent wall clock")
        seen.add(key)
        rows.append(dict(sample=index,dpi=dpi,fps=fps,quality=quality,prepare_us=wall,retire_us=release,
                         timeline_ticks=host[-1],critical_ticks=critical,parallel_ticks=side))
        if gpu:
            parts=lines[pos+3].split(" ")
            require(len(parts)==5 and parts[:2]==["r10-gpu-"+gpu,str(index)], "missing hardware check")
            rank,minimum,owner=(positive_number(value,True) for value in parts[2:])
            require(rank<32 and minimum<=1 and owner<=1 and (gpu!="low-power" or minimum)
                    and (gpu!="output" or owner), "unexpected hardware selection")
            rows[-1]["adapter"]=dict(policy=gpu,dxgi_ordinal=rank,
                                     is_minimum_power=bool(minimum),owns_output=bool(owner))
    return rows


def adapters(rows):
    # Report changes within a display instead of grouping mixed hardware
    # under the name of the last sample.
    groups={"96":[],"120":[]}
    for row in rows:
        group=groups[str(row["dpi"])]
        value=row["adapter"]
        for entry in group:
            if entry["actual"]==value:
                entry["count"]+=1
                break
        else:
            group.append(dict(actual=value,count=1))
    return groups


def stats(values):
    ordered=sorted(values)
    # Values are in 100 ns ticks, output in microseconds.
    return dict(median_us=median(ordered)/10, p95_us=ordered[math.ceil(0.95*len(ordered))-1]/10,
                max_us=ordered[-1]/10)


def explain(rows):
    total=sum(r["timeline_ticks"] for r in rows)
    critical={}
    for phase in rows[0]["critical_ticks"]:
        values=[r["critical_ticks"][phase] for r in rows]
        critical[phase]=dict(**stats(values),share=round(sum(values)/total,6))
    side={p:stats([r["parallel_ticks"][p] for r in rows]) for p in rows[0]["parallel_ticks"]}
    by_cost=sorted(rows,key=lambda row:row["timeline_ticks"])
    p95=by_cost[math.ceil(0.95*len(by_cost))-1]
    # The fastest route to an actionable finding is the *same* P95 sample.
    # Never sum stage percentiles taken from unrelated requests.
    paired={k:round(value/10,1) for k,value in p95["critical_ticks"].items()}
    return dict(count=len(rows),timeline=stats([r["timeline_ticks"] for r in rows]),
                outer=stats([r["prepare_us"]*10 for r in rows]),retire=stats([r["retire_us"]*10 for r in rows]),
                critical=critical,parallel=side,p95_sample=p95["sample"],p95_path_us=paired,
                worst_sample=by_cost[-1]["sample"])


def checked(path,folder=False):
    require(path.is_relative_to(BASE) and ".." not in path.parts, "scope")
    current=ROOT
    for component in path.relative_to(ROOT).parts:
        current/=component
        item=current.lstat()
        require(not stat.S_ISLNK(item.st_mode) and
                not getattr(item,"st_file_attributes",0)&stat.FILE_ATTRIBUTE_REPARSE_POINT, "linked artifact")
        if current!=path or folder:
            require(stat.S_ISDIR(item.st_mode), "evidence directory")
        else:
            require(stat.S_ISREG(item.st_mode) and item.st_nlink==1 and 0<item.st_size<=32768,
                    "invalid evidence")
    return item


def read(path):
    before=checked(path)
    with path.open("rb") as file:
        require(os.path.samestat(os.fstat(file.fileno()),before), "changed file")
        raw=file.read(before.st_size+1)
    require(len(raw)==before.st_size and os.path.samestat(checked(path),before), "unstable file")
    return raw


def review(stamp,save):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z",stamp), "session")
    folder=BASE/stamp
    raw=read(folder/"native.log")
    rows=parse(raw.decode("ascii").splitlines())
    probe=read(folder/"probe.sha256").decode("ascii")
    card=read(folder/"source.sha256").decode("ascii")
    require(re.fullmatch("[A-F0-9]{64}",probe) and card==sha256((HERE/"Surface.cs").read_bytes()).hexdigest().upper(),
            "unverified source")
    clips=folder/"clips"
    checked(clips/"scratch",True)
    require({p.name for p in clips.iterdir()}=={"scratch"} and not any((clips/"scratch").iterdir()),
            "unexpected media")
    schema = 2 if "host_after_ready" in rows[0]["critical_ticks"] else 1
    report=dict(schema=schema,scope="prepare and retire only",probe=probe,source=card,
                native_sha256=sha256(raw).hexdigest(),overall=explain(rows),first=rows[0],
                remaining=explain(rows[1:]),displays={str(d):explain([r for r in rows if r["dpi"]==d])
                                                   for d in (96,120)},samples=rows)
    if schema == 2:
        report["cancellation"] = interruptions(raw.decode("ascii").splitlines()[-6:-2])
    if "adapter" in rows[0]:
        report["adapter"]=adapters(rows)
    if save:
        stamp=datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ")
        output=folder/f"preparation-{stamp}.json"
        with output.open("x",encoding="utf8") as stream:
            json.dump(report,stream,indent=2,allow_nan=False)
        print(output.name)
    important=report["overall"]
    if "adapter" in report:
        print(json.dumps(dict(adapter=report["adapter"])))
    print(json.dumps(dict(count=len(rows),timeline=important["timeline"],outer=important["outer"],
                          retire=important["retire"],sample=important["p95_sample"],
                          p95_path_us=important["p95_path_us"],parallel=important["parallel"]),
                     allow_nan=False))


if __name__=="__main__":
    try:
        require(len(sys.argv)==2 or (len(sys.argv)==3 and sys.argv[2]=="--read-only"), "arguments")
        review(sys.argv[1],len(sys.argv)==2)
    except Exception as error:
        print("preparation check failed",type(error).__name__,file=sys.stderr)
        sys.exit(1)
