"""Independent checks for private F-09 settings clients. No desktop or app calls."""
from datetime import datetime, timezone
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import stat
import struct
import sys
import zlib

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from archive import BASE, COMMIT, ROOT, TAG, require
from assertions import verify as accounts

SPEC = importlib.util.spec_from_file_location("restore_png", HERE.parent / "export/verify.py")
PNG = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PNG)
FRAMES = ("initial", "native", "visible", "minimized", "away", "away-native", "return", "reopen")
REQUESTS = ("initial", "visible", "minimized", "reopen")
RGB_LIMIT = 2048 * 1400
MAX_IMAGE = 12 * 1024 * 1024


def groups(edition):
    require(edition in ("both", "legacy", "next"), "edition")
    return [(name, dpi) for dpi, names in ((96, ("legacy","next")), (120, ("next","legacy")))
            for name in names if edition in ("both", name)]


def safe(path, *, folder=False):
    require(path.is_relative_to(ROOT / "target") and ".." not in path.parts, "outside target")
    here = ROOT
    for item in path.relative_to(ROOT).parts:
        here /= item
        data = here.lstat()
        require(not stat.S_ISLNK(data.st_mode) and
                not getattr(data, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT, "linked file")
        if here != path or folder:
            require(stat.S_ISDIR(data.st_mode), "directory")
        else:
            require(stat.S_ISREG(data.st_mode) and data.st_nlink == 1, "unowned file")
    return data


def read(path, limit=512*1024):
    before = safe(path)
    require(0 < before.st_size <= limit, "size")
    with path.open("rb") as file:
        require(os.path.samestat(os.fstat(file.fileno()), before), "changed file")
        content = file.read(before.st_size + 1)
    require(len(content) == before.st_size and os.path.samestat(safe(path), before), "unstable file")
    return content


def digest(data):
    return hashlib.sha256(data).hexdigest().upper()


def unpack(data, width, height, channels):
    # GDI+ may encode either opaque RGB or RGBA. Bound decompression and
    # decode each row with the deterministic project PNG reference.
    stride = width*channels
    expected = (stride+1)*height
    decoder = zlib.decompressobj()
    raw = decoder.decompress(data,expected+1)
    require(len(raw)==expected and decoder.eof and not decoder.unused_data, "PNG length")
    packed = np.frombuffer(raw,dtype=np.uint8).reshape(height,stride+1)
    output = np.zeros((height,width,channels),dtype=np.uint8)
    prior = bytearray(stride)
    for y, record in enumerate(packed):
        kind = int(record[0])
        require(kind in range(5), "PNG filter")
        current = output[y]
        source = record[1:].reshape(width,channels)
        if kind == 0:
            current[:] = source
        elif kind == 1:
            np.cumsum(source,axis=0,dtype=np.uint8,out=current)
        elif kind == 2:
            np.add(source,output[y-1],out=current)
        else:
            above = output[y-1].tobytes() if y else prior
            row = bytearray(source.tobytes())
            for i, byte in enumerate(row):
                left = row[i-channels] if i>=channels else 0
                corner = above[i-channels] if i>=channels else 0
                row[i] = (byte+PNG.predictor(kind,left,above[i],corner)) & 255
            current[:] = np.frombuffer(row,dtype=np.uint8).reshape(width,channels)
    if channels == 4:
        require(np.all(output[:,:,3] == 255), "transparent client")
    return output[:,:,:3]


def decode(raw, size):
    require(raw[:8] == PNG.SIGNATURE and len(raw) <= MAX_IMAGE, "PNG")
    data = bytearray()
    offset = 8
    while offset < len(raw):
        length,tag = struct.unpack_from(">I4s",raw,offset)
        end = offset+8+length
        body = raw[offset+8:end]
        require(zlib.crc32(tag+body) == struct.unpack_from(">I",raw,end)[0], "PNG checksum")
        if offset == 8:
            require(tag == b"IHDR" and length == 13, "PNG header")
            width,height,bits,color,compression,filtering,interlace = struct.unpack(">IIBBBBB",body)
            require((width,height) == size and width>0 and height>0 and width*height<=RGB_LIMIT
                    and bits == 8 and color in (2,6) and not (compression or filtering or interlace),
                    "PNG format")
        elif tag == b"IDAT":
            data.extend(body)
        elif tag == b"IEND":
            require(not body and end+4 == len(raw) and data, "PNG termination")
            return unpack(data,width,height,3 if color==2 else 4)
        else:
            require(tag[0] >= 97 and tag not in (b"acTL",b"fcTL",b"fdAT"), "PNG chunk")
        offset=end+4
    raise ValueError("incomplete PNG")


def meaningful(rgb):
    # Both settings windows use the real dark theme. Require independent
    # light controls on a dark background in both navigation and content.
    h,w,_ = rgb.shape
    scores = []
    for area in (rgb[h//6:h*5//6,:w//4],rgb[h//6:h*5//6,w//3:w*19//20]):
        high = int(np.count_nonzero(np.min(area,axis=2) >= 120))
        low = int(np.count_nonzero(np.max(area,axis=2) <= 100))
        detail = int(np.count_nonzero(np.abs(np.diff(area[:,:,1].astype(np.int16),axis=1)) >= 24))
        scores.append(dict(light=high,dark=low,edges=detail))
    return all(s["light"]>=80 and s["dark"]>=600 and s["edges"]>=80 for s in scores),scores


def difference(a,b):
    if a.shape != b.shape:
        return {"same_extent":False,"changed_pixels":None}
    mask=np.any(a!=b,axis=2)
    return dict(same_extent=True,changed_pixels=int(np.count_nonzero(mask)),
                compared_pixels=int(mask.size))


def sequence(kind, displays, frames, requests, closures):
    require(len(frames)==8*len(displays) and len(requests)==4*len(displays)
            and len(closures)==2*len(displays) and displays==groups(kind), "matrix size")
    for n,(side,dpi) in enumerate(displays):
        label=f"{side}-{dpi}"
        for i,name in enumerate(FRAMES):
            row=frames[n*8+i]
            scale=216-dpi if name.startswith("away") else dpi
            require((row["case"],row["name"],row["dpi"]) == (label,name,scale)
                    and all(row[k] is True for k in ("foreground","unique","role","shielded"))
                    and row["appearance_checked"] is (side=="next")
                    and re.fullmatch("[A-F0-9]{64}",row["sha256"]), "client identity")
            w,h,t = row["width"],row["height"],row["restore_us"]
            require(all(type(v) is int for v in (w,h,t)) and 600<=w<=2048 and 370<=h<=1400
                    and (0<t if name in ("native","away-native") else t==0), "timing or geometry")
        for i,prior in enumerate(REQUESTS):
            row=requests[n*4+i]
            require(row["case"]==label and row["prior"]==prior
                    and row["unique"] is True and row["foreground"] is True
                    and row["reuse"] is (prior in ("visible","minimized"))
                    and row["iconic_before"] is (prior=="minimized"), "window reuse")
        for i,reason in enumerate(("initial","reopen")):
            row=closures[n*2+i]
            require(row["case"]==label and row["reason"]==reason
                    and row["visible"]==row["minimized"]==0 and type(row["destroyed"]) is bool
                    and (side=="legacy" or row["destroyed"]), "window retirement")


def assess_cleanup(probe,displays,frames,requests,overflow,placements,restores):
    """Keep the actual tray handoff, Shell cleanup and native restores separate."""
    require(type(probe) is bool and (not probe or any(k=="legacy" for k,_ in displays)),
            "invalid legacy probe")
    require(len(overflow)==len(requests)==4*len(displays) and len(placements)==4*len(displays)
            and len(restores)==2*len(displays), "unbalanced window checks")
    corrected=0
    for event,request in zip(overflow,requests,strict=True):
        require((event["case"],event["prior"])==(request["case"],request["prior"]) and
                event["foreground_before"] is True and event["empty"] is False and
                type(event["expanded"]) is bool and type(event["same_after"]) is bool and
                type(event["shell"]) is bool and type(event["waited"]) is int
                and event["waited"]>=0, "tray handoff")
        if event["same_after"]:
            require(event["same_process"] is True and not event["shell"], "ambiguous active client")
        else:
            require(event["expanded"] and event["shell"] and event["same_process"] is False
                    and event["waited"]>=375, "unrelated cleanup activation")
            corrected+=1
    delayed=[]
    for n,(side,dpi) in enumerate(displays):
        label=f"{side}-{dpi}"
        for i,name in enumerate(("initial","away","return","reopen")):
            event=placements[4*n+i]
            frame=frames[8*n+FRAMES.index(name)]
            require(event["case"]==label and event["phase"]==name and event["verified"] is True
                    and type(event["slot"]) is int and 0<=event["slot"]<5
                    and event["size"]==[frame["width"],frame["height"]]
                    and event["source_dpi"]==frame["dpi"], "unverified placement")
        for i,name in enumerate(("native","away-native")):
            observed=restores[2*n+i]
            frame=frames[8*n+FRAMES.index(name)]
            require(observed["case"]==label and observed["foreground"] is True and
                    observed["dpi"]==frame["dpi"] and type(observed["elapsed_us"]) is int
                    and observed["elapsed_us"]==frame["restore_us"] and type(observed["assisted"]) is bool,
                    "missing restore proof")
            if observed["assisted"]:
                require(side=="legacy" and probe and observed["elapsed_us"]>=4_500_000,
                        "unapproved restore assistance")
                delayed.append(f"{label}-{name}")
    return corrected,delayed


def read_records(folder, leaf):
    raw=read(folder / leaf)
    return [json.loads(line) for line in raw.decode("utf-8-sig").splitlines()]


def event_checks(events, session, result, displays):
    require(all(event["order"] == "next-first" for event in events), "launch order")
    def one(action):
        (item,) = (event["checks"] for event in events if event["action"] == action)
        return item
    busy = session.get("busy_annotation", False)
    require(type(busy) is bool, "shortcut mode")
    phases = ("before", "before-legacy", "started", "measured", "legacy-exit", "after")
    witness = [(event["action"], event["checks"].get("busy")) for event in events
               if event["action"].startswith("alt-a-")]
    require([name for name,_ in witness] == (["alt-a-" + step for step in phases] if busy else [])
            and all(value is True for _,value in witness), "ambient key changed")
    if busy:
        require(one("legacy-ready")["key"] == "Alt+A"
                and one("legacy-quit")["released_registered_key"] is False,
                "unowned legacy key")
    require(one("profiles")["id"]==session["id"] and one("profiles")["key"]=="Alt+Space"
            and one("next-ready")["healthy_marker"] is True and one("legacy-ready")["registered"] is (not busy),
            "unexpected launch")
    for child in ("legacy","next"):
        require(one("duplicate-"+child)["silent"] is True and one(child+"-quit")["normal_exit"] is True,
                "unexpected child")
    require(one("next-rebound")["key"]=="Ctrl+F9" and one("next-panel")["theme_changed"] is True
            and one("next-panel")["empty_context"] is True, "unverified neutral context")
    checks=["measurement-start","measurement-end","clean-exit"]
    for side,dpi in displays:
        key=f"{side}-{dpi}"
        checks += [key+"-before", key+"-after"]
        if side=="legacy":
            require(one(key+"-isolated")["next_unchanged"] is True, "other profile changed")
    for key in checks:
        item=one(key)
        require(item["legacy_sha256"]==result["legacy_config"] and item["next_sha256"]==result["next_config"]
                and item["distinct"] is True, "changed settings")


def verify_sampling(session, frames, placements):
    protected=[]
    if session["schema"] != 4:
        require("protect_sample" not in session
                and all("protected_sample" not in row for row in frames)
                and all("blocked" not in row for row in placements), "unexpected sampling mode")
        return protected
    enabled=session["protect_sample"]
    require(type(enabled) is bool, "sampling mode")
    for item in placements:
        require(type(item.get("blocked")) is bool
                and (not item["blocked"] or (enabled and item["slot"] == 4)), "unplanned placement")
    for row in frames:
        require(type(row.get("protected_sample")) is bool and row.get("ordinary_role_after") is True,
                "lost application role")
        if row["protected_sample"]:
            require(enabled, "unplanned capture protection")
            protected.append(row["case"]+"-"+row["name"])
    return protected


def audit(stamp):
    require(re.fullmatch(r"[0-9]{8}T[0-9]{6}\.[0-9]{7}Z",stamp), "run ID")
    folder=BASE/"restore"/stamp
    safe(folder, folder=True)
    require(not (folder/"failure.json").exists(), "failed native trial")
    session=json.loads(read(folder/"session.json"))
    result=json.loads(read(folder/"result.json"))
    profiles=session["id"]
    displays=groups(session["edition"])
    approval=read(BASE/"verified.json")
    approved=json.loads(approval)
    require((session["schema"] == 2 and "busy_annotation" not in session)
            or (session["schema"] in (3,4) and type(session.get("busy_annotation")) is bool), "schema")
    require(session["fresh"] is True and session["legacy_fixture"] is True
            and session["next_native"] is True and all(session[k] is False for k in
            ("formal_install","system_data","clipboard","network"))
            and session["legacy_revision"]==approved["commit"]==COMMIT and approved["tag"]==TAG
            and session["build"]==digest(approval) and session["legacy_sha256"]==approved["legacy_sha256"]
            and re.fullmatch("[A-F0-9]{64}",session["next_sha256"]) and re.fullmatch("[0-9a-f]{32}",profiles),
            "provenance")
    require(result["status"]=="captured" and result["groups"]==len(displays)
            and result["released"] is True and result["settings_unchanged"] is True
            and result["installed_legacy"] is False, "incomplete native capture")
    old=BASE/"runs"/profiles
    current=ROOT/"target/m3/profiles"/("pair-"+profiles)
    require(digest(read(old/"config.toml",65536))==result["legacy_config"]
            and digest(read(current/"config.toml",65536))==result["next_config"]
            and accounts(profiles,"Ctrl+F9")==result["accounting"], "profile integrity")
    events=read_records(folder,"events.jsonl")
    event_checks(events,session,result,displays)
    frames=read_records(folder,"frames.jsonl")
    requests=read_records(folder,"requests.jsonl")
    closures=read_records(folder,"closures.jsonl")
    sequence(session["edition"],displays,frames,requests,closures)
    placements=read_records(folder,"placement.jsonl")
    protected=verify_sampling(session,frames,placements)
    cleanup,assisted=assess_cleanup(session["legacy_refocus_probe"],displays,frames,requests,
                  read_records(folder,"overflow.jsonl"),placements,
                  read_records(folder,"restore.jsonl"))
    images,changes,times,failed=[],[],[],[]
    for n,(side,dpi) in enumerate(displays):
        baseline={}
        for frame in frames[n*8:n*8+8]:
            stage=frame["name"]
            stem=f"{side}-{dpi}-{stage}"
            raw=read(folder/(stem+".png"),MAX_IMAGE)
            require(digest(raw)==frame["sha256"], "image digest mismatch")
            rgb=decode(raw,(frame["width"],frame["height"]))
            present,scores=meaningful(rgb)
            images.append(dict(name=stem,content=present,regions=scores))
            if not present:
                failed.append(stem+"-blank")
            if stage in ("initial","away"):
                baseline[stage]=rgb
            else:
                source="away" if stage=="away-native" else "initial"
                diff=difference(baseline[source],rgb)
                changes.append(dict(name=stem,reference=source,**diff))
                if diff["changed_pixels"]!=0:
                    failed.append(stem+"-changed")
            if frame["restore_us"] and stem not in assisted:
                times.append(dict(edition=side,start_dpi=dpi,dpi=frame["dpi"],restore_us=frame["restore_us"]))
    status=("failed" if failed else "legacy-focus-failure" if assisted else
            "matched" if session["edition"]=="both" else "diagnostic")
    report=dict(status=status,failures=failed,legacy_focus_failures=assisted,cleanup_refocus=cleanup,
                busy_annotation=session.get("busy_annotation", False),protected_samples=protected,fixture="owned English dark settings clients",
                production=False,manual_review="separate",timing="SW_RESTORE to observed foreground and DwmFlush",
                raw_samples=times,content=images,comparisons=changes,closures=closures)
    timestamp=datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ")
    leaf=f"review-{timestamp}.json"
    with (folder/leaf).open("x",encoding="utf-8") as file:
        json.dump(report,file,indent=2,allow_nan=False)
    print(json.dumps(dict(report=leaf,groups=len(displays),status=status,images=len(images),failures=failed,
                          comparisons=len(changes),legacy_focus_failures=assisted,cleanup_refocus=cleanup,raw_samples=times),allow_nan=False))
    require(not failed, "client area differences")
    require(not assisted, "legacy did not activate after restore")


def archive_review():
    # Frozen run from .agents/work/m7-results.md. Read only the three
    # synthetic settings clients, never a Shell image or a user directory.
    run="20261214T134122.5870137Z"
    old="36E50191A6DDE735EA0D964ABA063B59A24D0EB6658F564715B8E5D30A12BA5D"
    folder=BASE/"evidence"/run
    safe(folder,folder=True)
    session=json.loads(read(folder/"session.json"))
    result=json.loads(read(folder/"result.json"))
    require(session["legacy_revision"]==COMMIT and session["legacy_sha256"].upper()==old
            and session["old_companion"] is True and session["formal_install"] is False
            and session["clipboard"] is False and session["network_services"] is False
            and session["signed_in_user_settings"] is False and result["status"]=="passed"
            and result["native_desktop"] is True and result["isolated_legacy"] is True
            and result["installed_legacy"] is False and result["completed"]==2
            and result["orders"]==["old-first","next-first"] and not (folder/"failure.json").exists(),
            "archived settings identity")
    rows=read_records(folder,"events.jsonl")
    summary,active=[],[]
    for order in ("old-first","next-first"):
        records=[event for event in rows if event["order"]==order]
        windows=[r["checks"] for r in records if r["action"]=="legacy-Settings"]
        crossing=[r["checks"] for r in records if r["action"]=="legacy-cross-display"]
        require(len(windows)==(2 if order=="next-first" else 1) and
                any(r["action"]=="legacy-guide-menu-settings" and r["checks"]["successful"] for r in records)
                and any(r["action"]=="completed" and r["checks"]["all_keys_released"] for r in records),
                "archived role")
        for i,item in enumerate(windows):
            phase="conflict" if i else "active"
            raw=read(folder/f"{order}-legacy-Settings-{phase}.png",MAX_IMAGE)
            size=struct.unpack_from(">II",raw,16)
            require(item["role_ok"] is True and (i and len(crossing)==1 or
                    size==(item["width"],item["height"])), "archived geometry")
            dpi=crossing[0]["dpi"] if i and crossing else item["dpi"]
            require(dpi in (96,120) and 600<=size[0]<=2048 and 370<=size[1]<=1400, "archived DPI")
            rgb=decode(raw,size)
            nonblank,regions=meaningful(rgb)
            summary.append(dict(order=order,phase=phase,dpi=dpi,size=size,content=nonblank,
                                sha256=digest(raw),regions=regions))
            if not i:
                active.append((dpi,rgb))
    delta=difference(active[0][1],active[1][1]) if active[0][0]==active[1][0] else None
    print(json.dumps(dict(run=run,only_archived=True,restoration_measured=False,
                          settings=summary,active_same_dpi_difference=delta), allow_nan=False))
    require(all(row["content"] for row in summary), "blank archived client")


def controls():
    def chunk(kind,payload):
        return struct.pack(">I",len(payload))+kind+payload+struct.pack(">I",zlib.crc32(kind+payload))
    def picture(colors,alpha):
        height,width,_=colors.shape
        src=np.concatenate((colors,np.full((height,width,1),255,np.uint8)),axis=2) if alpha else colors
        step=src.shape[2]
        lines=bytearray()
        for y,row in enumerate(src):
            style=y%5
            lines.append(style)
            data=row.tobytes()
            prior=src[y-1].tobytes() if y else bytes(len(data))
            for i,b in enumerate(data):
                left=data[i-step] if i>=step else 0
                top=prior[i]
                corner=prior[i-step] if i>=step else 0
                # Independent PNG filter construction, including Paeth ties.
                pa,pb,pc=abs(top-corner),abs(left-corner),abs(left+top-2*corner)
                nearest=left if pa<=pb and pa<=pc else top if pb<=pc else corner
                lines.append((b-(0,left,top,(left+top)//2,nearest)[style]) & 255)
        head=struct.pack(">IIBBBBB",width,height,8,6 if alpha else 2,0,0,0)
        return PNG.SIGNATURE+chunk(b"IHDR",head)+chunk(b"IDAT",zlib.compress(lines))+chunk(b"IEND",b"")
    src=np.full((110,160,3),29,np.uint8)
    src[21:89:6,4:151:3]=216
    src[16:19]=np.arange(160,dtype=np.uint8)[None,:,None]
    for alpha in (False,True):
        blob=picture(src,alpha)
        assert np.array_equal(decode(blob,(160,110)),src)
    assert meaningful(src)[0] and not meaningful(np.zeros_like(src))[0]
    stale=src.copy()
    stale[:,60:]=33
    assert not meaningful(stale)[0]
    stale=src.copy()
    stale[24,31,1]^=1
    assert difference(src,stale)["changed_pixels"]==1 and difference(src,src)["changed_pixels"]==0
    assert difference(src,stale[1:])["changed_pixels"] is None
    displays=groups("both")
    frames,requests,closes=[],[],[]
    for side,dpi in displays:
        label=f"{side}-{dpi}"
        for name in FRAMES:
            scale=216-dpi if name.startswith("away") else dpi
            frames.append(dict(case=label,name=name,dpi=scale,width=960,height=660,
                               restore_us=8520 if name in ("native","away-native") else 0,
                               foreground=True,unique=True,role=True,shielded=True,
                               appearance_checked=side=="next",sha256="C"*64))
        for prior in REQUESTS:
            requests.append(dict(case=label,prior=prior,unique=True,foreground=True,
                                 reuse=prior in ("visible","minimized"),iconic_before=prior=="minimized"))
        for reason in ("initial","reopen"):
            closes.append(dict(case=label,reason=reason,destroyed=side=="next",visible=0,minimized=0))
    def verify(a=frames,b=requests,c=closes):
        sequence("both",displays,a,b,c)
    verify()
    reference={"legacy_config":"A","next_config":"B"}
    actions={"profiles":dict(id="session",key="Alt+Space"),"next-ready":dict(healthy_marker=True),
             "legacy-ready":dict(registered=True),"next-rebound":dict(key="Ctrl+F9"),
             "next-panel":dict(theme_changed=True,empty_context=True)}
    for child in ("legacy","next"):
        actions["duplicate-"+child]=dict(silent=True)
        actions[child+"-quit"]=dict(normal_exit=True)
    names=["measurement-start","measurement-end","clean-exit"]
    for side,dpi in displays:
        names.extend([f"{side}-{dpi}-before",f"{side}-{dpi}-after"])
        if side=="legacy":
            actions[f"legacy-{dpi}-isolated"]=dict(next_unchanged=True)
    for name in names:
        actions[name]=dict(legacy_sha256="A",next_sha256="B",distinct=True)
    records=[dict(order="next-first",action=k,checks=v) for k,v in actions.items()]
    def evidence(items):
        event_checks(items,dict(id="session"),reference,displays)
    evidence(records)
    def conflict(items):
        event_checks(items,dict(id="session",busy_annotation=True),reference,displays)
    occupied = [dict(row, checks=dict(row["checks"])) for row in records]
    for action in occupied:
        if action["action"] == "legacy-ready":
            action["checks"].update(key="Alt+A", registered=False)
        if action["action"] == "legacy-quit":
            action["checks"].update(released_registered_key=False)
    occupied.extend(dict(order="next-first", action="alt-a-"+name, checks=dict(busy=True))
                    for name in ("before","before-legacy","started","measured","legacy-exit","after"))
    conflict(occupied)
    bad=[lambda:decode(blob[:-1],(160,110)),lambda:decode(blob+b"x",(160,110)),
         lambda:decode(blob,(161,110)),lambda:decode(blob[:49]+b"\x12\x34"+blob[51:],(160,110)),
         lambda:verify(frames[:-1]),lambda:verify(frames[::-1]),lambda:verify(b=requests[:-1]),
         lambda:verify(c=closes[:-1]),lambda:groups("other"),lambda:evidence(records[:-1]),
         lambda:evidence([*records,records[1]]),
         lambda:evidence([*records[:-1],dict(records[-1],checks=dict(records[-1]["checks"],next_sha256="C"))])]
    bad += [lambda:conflict(records),lambda:evidence(occupied),lambda:conflict(occupied[:-1]),
            lambda:conflict([*occupied[:-1],dict(occupied[-1],checks=dict(busy=False))]),
            lambda:conflict([dict(t,checks=dict(t["checks"],released_registered_key=True))
                             if t["action"]=="legacy-quit" else t for t in occupied])]
    for field,wrong in (("foreground",False),("shielded",False),("role",False),("unique",False),
                        ("dpi",120),("restore_us",1),("width",96),("sha256","bad")):
        changed=[dict(frames[0],**{field:wrong}),*frames[1:]]
        bad.append(lambda a=changed:verify(a))
    for i,field,wrong in ((1,"reuse",False),(2,"iconic_before",False),(0,"reuse",True),
                          (1,"unique",False),(3,"foreground",False)):
        changed=requests.copy()
        changed[i]=dict(changed[i],**{field:wrong})
        bad.append(lambda b=changed:verify(b=b))
    for i,field,wrong in ((0,"visible",1),(2,"destroyed",False),(1,"minimized",1)):
        changed=closes.copy()
        changed[i]=dict(changed[i],**{field:wrong})
        bad.append(lambda c=changed:verify(c=c))
    overflow=[dict(case=r["case"],prior=r["prior"],foreground_before=True,expanded=True,empty=False,
                   same_process=True,shell=False,same_after=True,waited=0) for r in requests]
    places=[dict(case=r["case"],phase=r["name"],verified=True,slot=0,size=[r["width"],r["height"]],
                 source_dpi=r["dpi"]) for r in frames if r["name"] in ("initial","away","return","reopen")]
    restores=[dict(case=r["case"],assisted=False,elapsed_us=r["restore_us"],foreground=True,dpi=r["dpi"])
              for r in frames if r["restore_us"]]
    def clean(p=False,f=frames,a=overflow,b=places,c=restores):
        return assess_cleanup(p,displays,f,requests,a,b,c)
    assert clean()==(0,[])
    shell=[dict(overflow[0],shell=True,same_process=False,same_after=False,waited=400),*overflow[1:]]
    assert clean(a=shell)==(1,[])
    delayed=restores.copy()
    slower=frames.copy()
    delayed[0]=dict(delayed[0],assisted=True,elapsed_us=4_500_001)
    slower[1]=dict(slower[1],restore_us=4_500_001)
    assert clean(True,slower,c=delayed)==(0,["legacy-96-native"])
    bad.extend((lambda:clean(a=overflow[:-1]),lambda:clean(b=places[:-1]),
                lambda:clean(c=restores[:-1]),lambda:clean(False,slower,c=delayed),
                lambda:clean(True,c=[dict(restores[0],assisted=True),*restores[1:]])))
    for name,value in (("prior","unknown"),("foreground_before",False),("empty",True),("expanded",False),
                       ("waited",374),("shell",False),("same_process",True),("case","foreign")):
        bad.append(lambda a=[dict(shell[0],**{name:value}),*shell[1:]]:clean(a=a))
    for name,value in (("slot",5),("verified",False),("phase","native"),("size",[959,660]),("source_dpi",120)):
        bad.append(lambda b=[dict(places[0],**{name:value}),*places[1:]]:clean(b=b))
    wrong=restores.copy()
    wrong[2]=dict(wrong[2],assisted=True,elapsed_us=4_900_000)
    later=frames.copy()
    later[9]=dict(later[9],restore_us=4_900_000)
    bad.append(lambda:clean(True,later,c=wrong))
    def sample(enabled=True, role=True, slot=4, blocked=True, used=True):
        return verify_sampling(dict(schema=4,protect_sample=enabled),
                [dict(case="next-96",name="away",protected_sample=used,ordinary_role_after=role)],
                [dict(blocked=blocked,slot=slot)])
    assert sample()==["next-96-away"] and sample(False,blocked=False,used=False)==[]
    bad += [lambda:sample(False),lambda:sample(role=False),lambda:sample(slot=2),
            lambda:sample(enabled=False,blocked=False),lambda:sample(used=1)]
    for index,trial in enumerate(bad):
        try:
            trial()
        except (RuntimeError,ValueError,struct.error,zlib.error):
            continue
        raise AssertionError(f"missed control {index}")
    print(f"RGB/RGBA, filters 0-4, one-pixel and blank controls, {len(bad)} invalid cases rejected")


if __name__=="__main__":
    try:
        (arg,)=sys.argv[1:]
        if arg=="--check":
            controls()
        elif arg=="--archive":
            archive_review()
        else:
            audit(arg)
    except Exception as error:
        # No raw path, title, TOML, UIA content or exception body.
        code = str(error) if type(error) is RuntimeError and re.fullmatch("[A-Za-z0-9 -]{1,50}",str(error)) else type(error).__name__
        print("settings verification failed",code,file=sys.stderr)
        sys.exit(1)
