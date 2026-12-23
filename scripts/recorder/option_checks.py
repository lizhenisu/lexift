"""Geometry checks on local physical positions from the recording toolbar."""
from verify import require


def check_options(dpi, menus):
    expected = {
        "record-timer": ["delay-3", "delay-5", "delay-10"],
        "record-video": ["record-30", "record-60", "record-standard", "record-high"],
        "record-audio": ["record-silent", "record-system", "record-mic", "record-mixed"],
    }
    require(dpi in (96, 120) and [m["entry"] for m in menus] == list(expected), "missing option groups")
    scale = dpi/96
    for row in menus:
        name = row["entry"]
        timer = name == "record-timer"
        items = row["buttons"]
        require(row["restored"] and row["double"] is timer and
                [button["id"] for button in items] == expected[name], "incorrect option order")
        require(abs(row["width"]-620*scale) <= 1 and abs(row["height"]-60*scale) <= 1,
                "unexpected option window size")
        edge = row["back_right"]
        for button in items:
            require(edge-1 <= button["left"] and button["width"] >= 43*scale and
                    30*scale <= button["height"] <= 34*scale and
                    0 <= button["top"] <= row["height"]-button["height"], "option overlap or clipping")
            edge = button["left"]+button["width"]
        require(0 <= row["width"]-edge <= 18*scale, "unused option area")
        if timer:
            require(0 < row["repeat_ms"] < row["limit_ms"], "timer double click outside system interval")
            require(max(b["width"] for b in items)-min(b["width"] for b in items) <= 2 and
                    items[1]["left"] <= row["trigger"] < items[1]["left"]+items[1]["width"],
                    "timer entry and choices are not aligned")
