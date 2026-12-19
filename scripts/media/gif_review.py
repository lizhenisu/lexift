"""Raw GIF checks shared by the host recorder and standalone media probes."""


def require(ok, stage):
    if not ok:
        raise AssertionError(stage)


def gif_blocks(data):
    require(data[:6] == b"GIF89a" and data[10] & 128, "global GIF palette")
    offset = 13 + (6 << (data[10] & 7))
    controls = []
    frames = 0
    infinite = False
    while offset < len(data):
        kind = data[offset]
        offset += 1
        if kind == 0x3B:
            require(offset == len(data) and infinite and len(controls) == frames, "GIF trailer")
            return controls
        if kind == 0x21:
            label = data[offset]
            offset += 1
            if label == 0xF9:
                require(data[offset] == 4, "GIF graphics control")
                flags = data[offset+1]
                require((flags >> 2) & 7 == 1, "GIF disposal must retain previous frame")
                require(frames or not (flags & 1), "first frame must be opaque")
                require(len(controls) == frames, "duplicate GIF graphics control")
                controls.append(int.from_bytes(data[offset+2:offset+4], "little"))
            elif label == 0xFF:
                infinite |= data[offset:offset+16] == b"\x0bNETSCAPE2.0\x03\x01\x00\x00"
        elif kind == 0x2C:
            require(not (data[offset+8] & 128), "unexpected local palette")
            require(len(controls) == frames + 1, "missing GIF graphics control")
            offset += 10
            frames += 1
        else:
            raise AssertionError("GIF block")
        while data[offset]:
            offset += 1 + data[offset]
        offset += 1
    raise AssertionError("missing GIF trailer")
