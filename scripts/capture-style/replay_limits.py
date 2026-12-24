"""Check both memory-replay timelines and independently decode each synthetic output."""
from copy import deepcopy
from hashlib import sha256


def require(ok):
    if not ok:
        raise ValueError("capture timeline does not match its physical inputs")


def budget(record):
    cards = record["cards"]
    require(len(cards) == 2 and [c["dpi"] for c in cards] == [96,120])
    for card in cards:
        for key, least in (("width",900), ("height",580)):
            require(type(card[key]) is int and least <= card[key] <= 32768)
    size = sum(c["width"]*c["height"]*4 for c in cards)
    frames = (512 << 20) // (size+2*16)
    require(size == record["pixel_bytes"] and frames == record["frames"] and 3 <= frames < 100)
    return frames


def route(dpi, oldest):
    prefix = f"{dpi}-limits-"
    expected = []
    for action, key, shift, numbers in (
        ("older",82,False,range(103,3,-1)),
        ("newer",82,True,range(5,104)),
        ("previous",188,False,range(103,oldest-1,-1)),
        ("next",190,False,[*range(oldest+1,104),0]),
        ("recall",188,False,range(103,oldest-1,-1)),
        ("current",82,False,[oldest]),
    ):
        for number in numbers:
            expected.append(dict(test=prefix+action,key=key,shift=shift,observed=number))
    return expected


def boundary(name, key, shift=False):
    return dict(test=name,key=key,shift=shift,boundary=True,unchanged=True)


def edges(prefix):
    return [boundary(prefix+"older",82),boundary(prefix+"newer",82,True),
            boundary(prefix+"previous",188),boundary(prefix+"next",190)]


def restart(prefix):
    return [boundary(prefix+"restart",82),boundary(prefix+"restart",188)]


def check_steps(expected, actual):
    require(expected == actual)
    for event in actual:
        require(type(event["shift"]) is bool and type(event["key"]) is int)
        if "observed" in event:
            require(type(event["observed"]) is int)
        else:
            require(event["boundary"] is True and event["unchanged"] is True)


def colors(dpi, palette):
    pair = {96:("24465B","C27334"),120:("584676","57724F")}[dpi]
    return bytes.fromhex(pair[palette]) + b"\xff"


def verify(dpi, rows, steps, load, decode):
    prefix = f"{dpi}-limits-"
    require(dpi in (96,120) and len(rows)==113 and rows[0]["test"]==f"{dpi}-limits")
    count = budget(rows[0])
    oldest = 104-count
    check_steps(route(dpi,oldest),steps)
    check_steps(edges(prefix),rows[104:108])
    check_steps(restart(prefix),rows[110:112])
    last = rows[-1]
    require(last["test"] == prefix+"end" and last["regions"] == 100 and last["frames"] == count)
    require(last["stable_output"] is True and last["restarted"] is True)
    total, saved, memory, handles = 0, {}, [], []

    def inspect(row, name, number, palette):
        require(row["test"] == prefix+name and row["number"] == number and row["palette"] == palette)
        require(type(row["number"]) is int and type(row["palette"]) is int)
        require(row["retired"] is True and row["focus_restored"] is True and row["same_session"] is True)
        for key, series in (("private_bytes",memory), ("handles",handles)):
            value = row[key]
            require(type(value) is int and 0 < value < 2**63)
            series.append(value)
        raw, bitmap = load(prefix+name+"-source"), load(prefix+name)
        for blob, key in ((raw,"digest"),(bitmap,"gdi")):
            require(sha256(blob).hexdigest().upper() == row[key])
        w, h, pixels = decode(raw)
        require(w == 240+number and h == 144 and (w,h,pixels) == decode(bitmap))
        require(pixels == colors(dpi,palette) * (w*h))
        return w*h

    for n,row in enumerate(rows[1:104],1):
        total += inspect(row,"seed-"+str(n), n, n%2)
        saved[n] = row["digest"]
    require(len(set(saved.values())) == 103)
    total += inspect(rows[108],"recall",oldest,oldest%2)
    total += inspect(rows[109],"current",oldest,1-oldest%2)
    require(rows[108]["digest"] == saved[oldest] and rows[109]["digest"] not in saved.values())
    return dict(outputs=105, pixels=total, regions=100, frames=count, distinct=103, steps=len(steps),
                oldest=oldest,peak_private=max(memory),last_private=memory[-1],
                peak_handles=max(handles),last_handles=handles[-1])


def controls():
    # Exercise the oracle's ordering, independent of any actual desktop.
    dpi = 96
    prefix = "96-limits-"
    cards = [dict(dpi=96,width=1920,height=1080),dict(dpi=120,width=2560,height=1440)]
    byte_count = 4*(1920*1080+2560*1440)
    count = (512<<20)//(byte_count+32)
    oldest = 104-count
    steps = route(dpi,oldest)
    all_files = {}

    def output(tag,n,palette):
        key = prefix+tag
        blob = bytes([n,palette])
        all_files[key+"-source"],all_files[key] = blob,blob+b"read"
        return dict(test=key,number=n,palette=palette,retired=True,same_session=True,focus_restored=True,
                    private_bytes=5, handles=6, digest=sha256(blob).hexdigest().upper(),
                    gdi=sha256(blob+b"read").hexdigest().upper())

    def sample(data):
        width = 240+data[0]
        return width,144,colors(dpi,data[1])*(width*144)

    rows = [dict(test="96-limits",cards=cards,pixel_bytes=byte_count,frames=count),
            *(output(f"seed-{n}",n,n%2) for n in range(1,104)),*edges(prefix),
            output("recall",oldest,oldest%2),output("current",oldest,1-oldest%2),
            *restart(prefix),dict(test=prefix+"end",regions=100,frames=count,stable_output=True,restarted=True)]
    require(verify(dpi, rows, steps, all_files.__getitem__,sample)["outputs"]==105)
    invalid = [(rows[1:],steps),(rows,steps[:-1]),(rows,[steps[1],steps[0],*steps[2:]])]
    for index, key, change in ((0,"pixel_bytes",0),(0,"frames",count+1),(2,"number",3),
                               (50,"palette",True),(78,"digest","BAD"),(81,"focus_restored",False),
                               (95,"retired",False),(103,"handles",-1),(104,"shift",True),
                               (106,"key",190),(108,"gdi",rows[1]["gdi"]),(109,"same_session",False),
                               (110,"boundary",False),(112,"regions",99),(112,"restarted",False)):
        modified=deepcopy(rows)
        modified[index][key]=change
        invalid.append((modified,steps))
    for index,key,change in ((0,"key",188),(99,"observed",3),(100,"shift",False),
                             (199,"observed",102),(-1,"observed",103)):
        trace = deepcopy(steps)
        trace[index][key] = change
        invalid.append((rows,trace))
    for group,events in invalid:
        try:
            verify(dpi,group,events,all_files.__getitem__,sample)
        except (ValueError,KeyError):
            continue
        raise AssertionError("invalid limits fixture accepted")
    try:
        verify(dpi,rows,steps,all_files.__getitem__,lambda b: sample(bytes([b[0],1-b[1]])))
    except ValueError:
        return len(invalid)+1
    raise AssertionError("wrong palette accepted")
