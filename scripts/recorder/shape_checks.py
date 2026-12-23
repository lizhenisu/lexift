"""Independent geometry and pixel proof for a cancelled polygon recording."""
import hashlib
import numpy as np
from verify import probe, require, stream


def check_restored(image):
    require(image.shape == (360, 640, 4) and image.dtype == np.uint8, "restored PNG pixels")
    y, x = np.ogrid[:360, :640]
    # Rasterise directly from the two input triangles at pixel centres.
    # No application mask or annotation metadata is read here.
    outer = (2*x+1)*360 + (2*y+1)*640 < 2*640*360
    hole = ((x >= 180) & (y >= 84) &
            ((2*(x-180)+1)*56 + (2*(y-84)+1)*64 < 2*64*56))
    expected = outer & ~hole
    alpha = image[:, :, 3]
    require(np.array_equal(alpha >= 128, expected), "selection or hole moved")
    require(abs(int(alpha.sum())/255 - 113408) < 4 and
            np.count_nonzero((alpha > 0) & (alpha < 255)) > 640, "polygon coverage")
    require(not image[alpha == 0, :3].any(), "hidden RGB outside selection")
    # The initial pencil line must remain. The recording-only rectangle
    # from (104,184) to (416,280) must not be part of the original image.
    rgb = image[:, :, :3].astype(np.int16)
    blue = [51, 85, 170]
    red = [217, 71, 43]
    require(np.all(rgb[253, 44:126] == red), "missing original ink")
    ink = ((x >= 25) & (x <= 146) & (y >= 238) & (y <= 268))
    clean = ((alpha == 255) & (y >= 160) & ((y < 200) | (y >= 228)) & ~ink)
    require(np.count_nonzero(clean) > 18000 and np.all(rgb[clean] == blue),
            "temporary drawing leaked into restored PNG")
    require(np.all(rgb[88:112, 159:178] == [255, 0, 0]) and
            np.all(alpha[88:102, 183:211] == 0), "source pixels or transparency lost")
    return dict(area_pixels=int(expected.sum()), hole_pixels=int(hole.sum()),
                transparent=int(np.count_nonzero(alpha == 0)),
                ink_pixels=int(np.count_nonzero(np.all(rgb == red, axis=2))))


def check_frame(image):
    # WGC is deliberately bound to the generated source HWND. The movie
    # contains the bounding rectangle, including both transparent PNG areas.
    require(image.shape == (360, 640, 3), "polygon movie bounds")
    for block, color in ((image[91:105, 187:207], [255, 0, 0]),
                         (image[290:332, 518:580], [51, 85, 170])):
        require(np.max(np.abs(block.astype(np.int16) - color)) <= 15, "polygon masked the video")


def check_shape(folder, setup, events):
    require(setup["drawing"] and not setup["gif"] and not setup["edited"] and
            setup["source"] == "guarded synthetic rear HWND", "shaped recording fixture")
    steps = [e for e in events if e["step"] in
             ("shape-selected", "draw", "discard", "shape-restored", "saved")]
    require([e["step"] for e in steps] ==
            ["shape-selected", "draw", "discard", "shape-restored", "shape-selected", "saved"],
            "shape rollback order")
    for i, row, entry in ((1, steps[0], "G"), (2, steps[4], "menu")):
        require(row == {"step": "shape-selected", "pass": i, "width": 640, "height": 360,
                        "hole": True, "stroke": True, "entry": entry}, "missing shaped selection")
    draw = steps[1]
    require(draw == dict(step="draw", undo=True, tools_hidden=True, plane=17, tools=17, bar=17),
            "shaped recording tool isolation")
    path = folder / "restored.png"
    require(path.is_file() and not path.is_symlink() and 0 < path.stat().st_size <= 2*1024*1024,
            "restored PNG missing")
    digest = hashlib.sha256(path.read_bytes()).hexdigest().upper()
    require(steps[3] == dict(step="shape-restored", original_undo=True, redo=False, clipboard=False,
                             width=640, height=360, recording_retired=True, sha256=digest),
            "restored PNG identity or undo history")
    info = probe(path, "-show_streams")["streams"]
    require(len(info) == 1 and info[0]["codec_name"] == "png" and info[0]["pix_fmt"] == "rgba" and
            (info[0]["width"], info[0]["height"]) == (640, 360), "restored PNG metadata")
    frames = stream(path, 640*360*4, 1, "-map", "0:v:0", "-frames:v", "2",
                    "-pix_fmt", "rgba", "-f", "rawvideo")
    pixels = next(frames)
    require(next(frames, None) is None, "multiple restored frames")
    return check_restored(np.frombuffer(pixels, np.uint8).reshape(360, 640, 4))
